use crate::models::{AgentEntry, AgentStatus, LaunchMode};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;

fn matches_agent_process(agent: &AgentEntry, proc_name: &str, proc_exe: &str) -> bool {
    let lower_proc_name = proc_name.to_lowercase();
    let lower_proc_exe = proc_exe.to_lowercase();
    let lower_target = agent.executable_path.to_lowercase();

    // Special handling for Claude Desktop vs Claude Code CLI (both named claude.exe)
    if agent.signature_id.as_deref() == Some("claude-desktop") {
        return lower_proc_name == "claude.exe" && lower_proc_exe.contains("anthropicclaude");
    }
    if agent.signature_id.as_deref() == Some("claude-code") {
        return lower_proc_name == "claude.exe" && !lower_proc_exe.contains("anthropicclaude");
    }

    // Special handling for Codex Appx (executable_path is shell:AppsFolder\..., actual exe is WindowsApps\OpenAI.Codex...\ChatGPT.exe)
    if agent.signature_id.as_deref() == Some("codex-desktop") {
        return lower_proc_exe.contains("openai.codex")
            || (lower_proc_name == "chatgpt.exe" && lower_proc_exe.contains("codex"));
    }

    if agent.launch_mode == LaunchMode::Executable && !lower_target.is_empty() && lower_proc_exe == lower_target {
        return true;
    }

    if !agent.process_names.is_empty() {
        return agent
            .process_names
            .iter()
            .any(|pn| pn.to_lowercase() == lower_proc_name);
    }

    if let Some(target_file) = Path::new(&lower_target).file_name().and_then(|s| s.to_str()) {
        return lower_proc_name == target_file;
    }

    false
}

pub fn get_agent_statuses(agents: &[AgentEntry]) -> Vec<AgentStatus> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    agents
        .iter()
        .map(|agent| {
            let mut pids = Vec::new();
            let mut memory_bytes: u64 = 0;

            for (pid, proc_info) in sys.processes() {
                let proc_name = proc_info.name().to_string_lossy();
                let proc_exe = proc_info
                    .exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();

                if matches_agent_process(agent, &proc_name, &proc_exe) {
                    pids.push(pid.as_u32());
                    memory_bytes += proc_info.memory();
                }
            }

            // For Electron/multi-process desktop apps, instance_count = 1 if running (or pids.len() for CLI)
            let instance_count = if pids.is_empty() {
                0
            } else if matches!(agent.launch_mode, LaunchMode::CliTerminal) {
                pids.len()
            } else {
                1
            };

            AgentStatus {
                id: agent.id.clone(),
                running: !pids.is_empty(),
                pids,
                instance_count,
                memory_mb: memory_bytes / (1024 * 1024),
            }
        })
        .collect()
}

pub fn start_agent(agent: &AgentEntry, override_dir: Option<String>) -> Result<(), String> {
    let work_dir = override_dir
        .filter(|d| !d.trim().is_empty())
        .or_else(|| agent.working_dir.clone())
        .filter(|d| Path::new(d).exists());

    match agent.launch_mode {
        LaunchMode::Appx => {
            Command::new("explorer.exe")
                .arg(&agent.executable_path)
                .spawn()
                .map_err(|e| format!("启动商店应用失败: {}", e))?;
        }
        LaunchMode::Executable => {
            let mut cmd = Command::new(&agent.executable_path);
            if !agent.args.trim().is_empty() {
                let args: Vec<&str> = agent.args.split_whitespace().collect();
                cmd.args(args);
            }
            if let Some(dir) = work_dir {
                cmd.current_dir(dir);
            }
            cmd.creation_flags(DETACHED_PROCESS)
                .spawn()
                .map_err(|e| format!("启动程序失败 ({}): {}", agent.executable_path, e))?;
        }
        LaunchMode::CliTerminal => {
            let dir = work_dir.unwrap_or_else(|| {
                std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string())
            });
            let escaped_dir = dir.replace('\'', "''");
            let escaped_exe = agent.executable_path.replace('\'', "''");
            let extra_args = if agent.args.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", agent.args.trim())
            };
            let ps_command = format!(
                "Set-Location -LiteralPath '{}'; & '{}'{}",
                escaped_dir, escaped_exe, extra_args
            );

            // Check if Windows Terminal (wt.exe) is available
            let has_wt = Command::new("where.exe")
                .arg("wt.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);

            if has_wt {
                Command::new("wt.exe")
                    .args([
                        "-d",
                        &dir,
                        "powershell.exe",
                        "-NoExit",
                        "-Command",
                        &ps_command,
                    ])
                    .spawn()
                    .map_err(|e| format!("在 Windows Terminal 中启动 CLI 失败: {}", e))?;
            } else {
                Command::new("cmd.exe")
                    .args([
                        "/C",
                        "start",
                        &agent.name,
                        "powershell.exe",
                        "-NoExit",
                        "-Command",
                        &ps_command,
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("在 PowerShell 中启动 CLI 失败: {}", e))?;
            }
        }
        LaunchMode::Command => {
            let mut cmd = Command::new("cmd.exe");
            let full_cmd = if agent.args.trim().is_empty() {
                agent.executable_path.clone()
            } else {
                format!("{} {}", agent.executable_path, agent.args)
            };
            cmd.args(["/C", "start", "", "cmd.exe", "/K", &full_cmd]);
            if let Some(dir) = work_dir {
                cmd.current_dir(dir);
            }
            cmd.creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("执行命令失败: {}", e))?;
        }
    }

    Ok(())
}

fn run_taskkill(pids: &[u32], force: bool) {
    for pid in pids {
        let mut args = Vec::new();
        if force {
            args.push("/F");
        }
        args.push("/T");
        args.push("/PID");
        let pid_str = pid.to_string();
        args.push(&pid_str);

        let _ = Command::new("taskkill.exe")
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

pub fn stop_agent(agent: &AgentEntry, force: bool) -> Result<(), String> {
    let statuses = get_agent_statuses(std::slice::from_ref(agent));
    let Some(status) = statuses.first() else {
        return Ok(());
    };

    if status.pids.is_empty() {
        return Ok(());
    }

    if !force {
        // First try graceful close
        run_taskkill(&status.pids, false);

        // Wait up to 1.2s for processes to exit gracefully
        for _ in 0..6 {
            thread::sleep(Duration::from_millis(200));
            let check = get_agent_statuses(std::slice::from_ref(agent));
            if check.first().map(|s| !s.running).unwrap_or(true) {
                return Ok(());
            }
        }
    }

    // Fallback (or direct force): kill remaining process tree forcefully
    let remaining = get_agent_statuses(std::slice::from_ref(agent))
        .first()
        .map(|s| s.pids.clone())
        .unwrap_or_default();
    if !remaining.is_empty() {
        run_taskkill(&remaining, true);
        thread::sleep(Duration::from_millis(250));
    }

    let still_alive = get_agent_statuses(std::slice::from_ref(agent))
        .first()
        .map(|s| s.running)
        .unwrap_or(false);
    if still_alive {
        return Err(format!("无法关闭 {}（部分进程可能正在运行于更高权限）", agent.name));
    }

    Ok(())
}

pub fn restart_agent(agent: &AgentEntry, override_dir: Option<String>) -> Result<(), String> {
    stop_agent(agent, false)?;
    thread::sleep(Duration::from_millis(300));
    start_agent(agent, override_dir)
}

pub fn open_in_explorer(path: &str) -> Result<(), String> {
    if path.starts_with("shell:") {
        return Err("Microsoft Store 应用没有可直接打开的本地文件夹路径".to_string());
    }
    let p = Path::new(path);
    if p.is_file() {
        Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    } else if p.is_dir() {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    } else if let Some(parent) = p.parent() {
        if parent.exists() {
            Command::new("explorer.exe")
                .arg(parent)
                .spawn()
                .map_err(|e| format!("打开文件夹失败: {}", e))?;
        } else {
            return Err("目标路径不存在".to_string());
        }
    } else {
        return Err("无效路径".to_string());
    }
    Ok(())
}
