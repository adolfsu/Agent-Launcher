use crate::models::{ActivityState, AgentEntry, AgentKind, AgentStatus, LaunchMode, WindowState};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Process, ProcessesToUpdate, System};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    GetProcessIoCounters, OpenProcess, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;

pub(crate) fn normalized_executable(path: &str) -> String {
    let path = path.replace('/', "\\").to_lowercase();
    if let Some(unc) = path.strip_prefix(r"\\?\unc\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
    }
}

fn squirrel_image(target: &Path, image: &Path) -> bool {
    let Some(version_dir) = image.parent() else {
        return false;
    };
    image.file_name() == target.file_name()
        && version_dir.parent() == target.parent()
        && version_dir
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|name| name.strip_prefix("app-"))
            .is_some_and(|v| !v.is_empty())
}

fn workbuddy_image(target: &Path, image: &Path) -> bool {
    // WorkBuddy.exe hands off to versions\<version>\WorkBuddy-app.exe and exits.
    if !target.ends_with("workbuddy.exe") || !image.ends_with("workbuddy-app.exe") {
        return false;
    }
    let (Some(root), Some(version_dir)) = (target.parent(), image.parent()) else {
        return false;
    };
    version_dir.parent() == Some(root.join("versions").as_path())
        && version_dir
            .file_name()
            .is_some_and(|v| v.as_encoded_bytes().first().is_some_and(u8::is_ascii_digit))
}

fn is_codex_desktop_image(path: &str) -> bool {
    // Only the GUI image identifies the desktop app. The same package can contain CLI binaries.
    (path.ends_with(r"\chatgpt.exe") && path.contains("codex"))
        || (path.ends_with(r"\app\codex.exe") && path.contains(r"\openai.codex_"))
}

fn desktop_owns_codex<'a>(ancestors: impl Iterator<Item = (&'a OsStr, Option<&'a Path>)>) -> bool {
    for (name, exe) in ancestors {
        match name.to_string_lossy().to_ascii_lowercase().as_str() {
            "chatgpt.exe" if exe.is_none() => return true,
            "chatgpt.exe" | "codex.exe"
                if exe.is_some_and(|p| {
                    is_codex_desktop_image(&normalized_executable(&p.to_string_lossy()))
                }) =>
            {
                return true
            }
            // A user can open a terminal from the desktop app and run the very same binary.
            "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "bash.exe"
            | "sh.exe"
            | "windowsterminal.exe"
            | "conhost.exe" => return false,
            _ => {}
        }
    }
    false
}

fn matches_process_with_ancestors<'a>(
    agent: &AgentEntry,
    proc_name: &str,
    proc_exe: &str,
    ancestors: impl Iterator<Item = (&'a OsStr, Option<&'a Path>)>,
) -> bool {
    // Desktop's app-server can use the exact same codex.exe as a standalone CLI.
    // Do this even when only the CLI card is queried (e.g. for stop/restart).
    if (agent.kind == AgentKind::Cli || agent.launch_mode == LaunchMode::CliTerminal)
        && proc_name.eq_ignore_ascii_case("codex.exe")
        && (is_codex_desktop_image(&normalized_executable(proc_exe))
            || desktop_owns_codex(ancestors))
    {
        return false;
    }
    matches_agent_process(agent, proc_name, proc_exe)
}

fn matches_agent_process(agent: &AgentEntry, proc_name: &str, proc_exe: &str) -> bool {
    let lower_proc_name = proc_name.to_lowercase();
    let lower_proc_exe = normalized_executable(proc_exe);
    let lower_target = normalized_executable(&agent.executable_path);

    // Desktop apps may bundle their own claude.exe / agy.exe. A configured native
    // CLI belongs to this entry only when its executable path matches. Never fall
    // back to the name when the path differs or cannot be read: stop uses these PIDs too.
    if (agent.launch_mode == LaunchMode::CliTerminal || agent.kind == AgentKind::Router)
        && Path::new(&agent.executable_path).is_absolute()
        && lower_target.ends_with(".exe")
    {
        return !lower_proc_exe.is_empty() && lower_proc_exe == lower_target;
    }

    // Special handling for Claude Desktop vs Claude Code CLI (both named claude.exe)
    if agent.signature_id.as_deref() == Some("claude-desktop") {
        return lower_proc_name == "claude.exe" && lower_proc_exe.contains("anthropicclaude");
    }
    if agent.signature_id.as_deref() == Some("claude-code") {
        return lower_proc_name == "claude.exe" && !lower_proc_exe.contains("anthropicclaude");
    }

    // Special handling for Codex Appx (executable_path is shell:AppsFolder\..., actual exe is WindowsApps\OpenAI.Codex...\ChatGPT.exe)
    if agent.signature_id.as_deref() == Some("codex-desktop") {
        return is_codex_desktop_image(&lower_proc_exe);
    }

    if agent.launch_mode == LaunchMode::Executable {
        if !lower_target.is_empty() && lower_proc_exe == lower_target {
            return true;
        }
        let target = Path::new(&lower_target);
        if target.is_absolute() && lower_target.ends_with(".exe") {
            // Unreadable or unrelated images must never enter the name-only stop list.
            let image = Path::new(&lower_proc_exe);
            return !lower_proc_exe.is_empty()
                && (squirrel_image(target, image) || workbuddy_image(target, image));
        }
    }

    if !agent.process_names.is_empty() {
        return agent
            .process_names
            .iter()
            .any(|pn| pn.to_lowercase() == lower_proc_name);
    }

    if let Some(target_file) = Path::new(&lower_target)
        .file_name()
        .and_then(|s| s.to_str())
    {
        return lower_proc_name == target_file;
    }

    false
}

fn process_ancestors<'a>(sys: &'a System, child: &'a Process) -> impl Iterator<Item = &'a Process> {
    std::iter::successors(Some(child), move |child| {
        let parent = sys.process(child.parent()?)?;
        // A dead process's PID may already have been reassigned.
        (parent.pid() != child.pid() && parent.start_time() <= child.start_time()).then_some(parent)
    })
    .skip(1)
    .take(32)
}

fn console_owners(sys: &System, child: &Process, owners: &mut Vec<u32>) {
    // Classic console windows can report the shell's PID instead of its CLI child's.
    // Stop at the parent application; a shared graphical terminal is not a console owner.
    for parent in process_ancestors(sys, child).take(8) {
        let name = parent.name().to_string_lossy().to_ascii_lowercase();
        match name.as_str() {
            "cmd.exe" | "powershell.exe" | "pwsh.exe" | "conhost.exe" => {
                let pid = parent.pid().as_u32();
                if !owners.contains(&pid) {
                    owners.push(pid);
                }
            }
            "node.exe" | "bun.exe" | "bash.exe" | "sh.exe" => {}
            _ => break,
        }
    }
}

pub fn get_agent_statuses(agents: &[AgentEntry]) -> Vec<AgentStatus> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    agents
        .iter()
        .map(|agent| {
            // Resolve configured executable symlinks once per refresh, not once per process.
            let mut matching_agent = agent.clone();
            if (matches!(
                agent.launch_mode,
                LaunchMode::CliTerminal | LaunchMode::Executable
            ) || agent.kind == AgentKind::Router)
                && Path::new(&agent.executable_path).is_absolute()
                && agent.executable_path.to_lowercase().ends_with(".exe")
            {
                if let Ok(path) = std::fs::canonicalize(&agent.executable_path) {
                    matching_agent.executable_path = path.to_string_lossy().into_owned();
                }
            }
            let mut pids = Vec::new();
            let mut owners = Vec::new();
            let mut memory_bytes: u64 = 0;

            for (pid, proc_info) in sys.processes() {
                let proc_name = proc_info.name().to_string_lossy();
                let proc_exe = proc_info
                    .exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();

                let ancestors = process_ancestors(&sys, proc_info).map(|p| (p.name(), p.exe()));
                if matches_process_with_ancestors(&matching_agent, &proc_name, &proc_exe, ancestors)
                {
                    pids.push(pid.as_u32());
                    if matches!(
                        agent.launch_mode,
                        LaunchMode::CliTerminal | LaunchMode::Command
                    ) {
                        console_owners(&sys, proc_info, &mut owners);
                    }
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
                console_owners: owners,
                instance_count,
                memory_mb: memory_bytes / (1024 * 1024),
                window_state: WindowState::None,
                activity: ActivityState::Idle,
                cpu_percent: 0.0,
                io_kbps: 0,
            }
        })
        .collect()
}

fn process_io_bytes(pid: u32) -> u64 {
    unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return 0;
        }
        let mut counters = std::mem::zeroed::<IO_COUNTERS>();
        let ok = GetProcessIoCounters(handle, &mut counters);
        CloseHandle(handle);
        if ok != 0 {
            counters
                .ReadTransferCount
                .saturating_add(counters.WriteTransferCount)
                .saturating_add(counters.OtherTransferCount)
        } else {
            0
        }
    }
}

fn is_active_worker_child(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "git.exe"
            | "rg.exe"
            | "ripgrep.exe"
            | "cargo.exe"
            | "rustc.exe"
            | "python.exe"
            | "python3.exe"
            | "pytest.exe"
            | "uv.exe"
            | "npm.exe"
            | "pnpm.exe"
            | "yarn.exe"
            | "bun.exe"
            | "tsc.exe"
            | "esbuild.exe"
            | "go.exe"
            | "gcc.exe"
            | "clang.exe"
            | "cl.exe"
            | "msbuild.exe"
            | "cmake.exe"
            | "ninja.exe"
            | "curl.exe"
    )
}

#[derive(Default)]
struct ActivityHistory {
    prev_io_bytes: u64,
    prev_sample: Option<Instant>,
    consecutive_active: u8,
    consecutive_idle: u8,
    state: ActivityState,
}

impl ActivityHistory {
    fn update(&mut self, sample_active: bool) -> ActivityState {
        if sample_active {
            self.consecutive_active = self.consecutive_active.saturating_add(1);
            self.consecutive_idle = 0;
            if self.consecutive_active >= 2 {
                self.state = ActivityState::Busy;
            }
        } else {
            self.consecutive_idle = self.consecutive_idle.saturating_add(1);
            self.consecutive_active = 0;
            if self.consecutive_idle >= 2 {
                self.state = ActivityState::Idle;
            }
        }
        self.state
    }
}

pub struct StatusMonitor {
    sys: System,
    history: HashMap<String, ActivityHistory>,
}

impl Default for StatusMonitor {
    fn default() -> Self {
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        Self {
            sys,
            history: HashMap::new(),
        }
    }
}

impl StatusMonitor {
    pub fn sample_statuses(&mut self, agents: &[AgentEntry]) -> Vec<AgentStatus> {
        let now = Instant::now();
        self.sys.refresh_processes(ProcessesToUpdate::All, true);

        // Build parent -> children map once per refresh so descendant lookup is O(V+E).
        let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut pid_names: HashMap<u32, String> = HashMap::new();
        let mut pid_cpu: HashMap<u32, f32> = HashMap::new();
        for (pid, proc_info) in self.sys.processes() {
            let u = pid.as_u32();
            pid_names.insert(u, proc_info.name().to_string_lossy().into_owned());
            pid_cpu.insert(u, proc_info.cpu_usage());
            if let Some(parent) = proc_info.parent() {
                children_map.entry(parent.as_u32()).or_default().push(u);
            }
        }

        let active_agent_ids: HashSet<&str> = agents.iter().map(|a| a.id.as_str()).collect();
        self.history
            .retain(|id, _| active_agent_ids.contains(id.as_str()));

        agents
            .iter()
            .map(|agent| {
                let mut matching_agent = agent.clone();
                if (matches!(
                    agent.launch_mode,
                    LaunchMode::CliTerminal | LaunchMode::Executable
                ) || agent.kind == AgentKind::Router)
                    && Path::new(&agent.executable_path).is_absolute()
                    && agent.executable_path.to_lowercase().ends_with(".exe")
                {
                    if let Ok(path) = std::fs::canonicalize(&agent.executable_path) {
                        matching_agent.executable_path = path.to_string_lossy().into_owned();
                    }
                }

                let mut pids = Vec::new();
                let mut owners = Vec::new();
                let mut memory_bytes: u64 = 0;

                for (pid, proc_info) in self.sys.processes() {
                    let proc_name = proc_info.name().to_string_lossy();
                    let proc_exe = proc_info
                        .exe()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();

                    let ancestors =
                        process_ancestors(&self.sys, proc_info).map(|p| (p.name(), p.exe()));
                    if matches_process_with_ancestors(
                        &matching_agent,
                        &proc_name,
                        &proc_exe,
                        ancestors,
                    ) {
                        pids.push(pid.as_u32());
                        if matches!(
                            agent.launch_mode,
                            LaunchMode::CliTerminal | LaunchMode::Command
                        ) {
                            console_owners(&self.sys, proc_info, &mut owners);
                        }
                        memory_bytes += proc_info.memory();
                    }
                }

                let running = !pids.is_empty();
                let instance_count = if pids.is_empty() {
                    0
                } else if matches!(agent.launch_mode, LaunchMode::CliTerminal) {
                    pids.len()
                } else {
                    1
                };

                let (activity, cpu_percent, io_kbps) = if !running {
                    self.history.remove(&agent.id);
                    (ActivityState::Idle, 0.0, 0)
                } else {
                    // Collect full descendant tree for CPU / IO / active worker checks.
                    let mut tree_pids: HashSet<u32> = HashSet::new();
                    let mut stack: Vec<u32> = pids.clone();
                    let mut has_worker_child = false;
                    let root_set: HashSet<u32> = pids.iter().copied().collect();
                    while let Some(p) = stack.pop() {
                        if !tree_pids.insert(p) {
                            continue;
                        }
                        if !root_set.contains(&p) {
                            if let Some(name) = pid_names.get(&p) {
                                if is_active_worker_child(name) {
                                    has_worker_child = true;
                                }
                            }
                        }
                        if let Some(kids) = children_map.get(&p) {
                            stack.extend(kids.iter().copied());
                        }
                    }

                    let cpu_sum: f32 = tree_pids
                        .iter()
                        .filter_map(|p| pid_cpu.get(p))
                        .copied()
                        .sum();
                    let io_total: u64 = tree_pids.iter().map(|p| process_io_bytes(*p)).sum();

                    let entry = self.history.entry(agent.id.clone()).or_default();
                    let io_kbps = if let Some(prev_at) = entry.prev_sample {
                        let elapsed = now.saturating_duration_since(prev_at).as_secs_f64();
                        if elapsed >= 0.2 {
                            let delta = io_total.saturating_sub(entry.prev_io_bytes);
                            ((delta as f64 / elapsed) / 1024.0) as u64
                        } else {
                            0
                        }
                    } else {
                        0
                    };
                    entry.prev_io_bytes = io_total;
                    entry.prev_sample = Some(now);

                    let sample_active = cpu_sum >= 4.0 || io_kbps >= 24 || has_worker_child;
                    let state = entry.update(sample_active);
                    ((state), (cpu_sum * 10.0).round() / 10.0, io_kbps)
                };

                AgentStatus {
                    id: agent.id.clone(),
                    running,
                    pids,
                    console_owners: owners,
                    instance_count,
                    memory_mb: memory_bytes / (1024 * 1024),
                    window_state: WindowState::None,
                    activity,
                    cpu_percent,
                    io_kbps,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AgentKind;

    fn native_cli(signature: &str, executable: &str, name: &str) -> AgentEntry {
        AgentEntry {
            id: signature.into(),
            name: signature.into(),
            signature_id: Some(signature.into()),
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            executable_path: executable.into(),
            args: String::new(),
            working_dir: None,
            process_names: vec![name.into()],
            description: String::new(),
            tags: vec![],
            pinned: false,
            is_auto_detected: true,
        }
    }

    #[test]
    fn desktop_absolute_path_excludes_other_installations_and_unreadable_images() {
        let mut editor = native_cli("editor", r"C:\Apps\Editor\editor.exe", "editor.exe");
        editor.kind = AgentKind::Desktop;
        editor.launch_mode = LaunchMode::Executable;
        for path in [
            r"D:\Other\editor.exe",
            "",
            r"C:\Apps\Editor2\app-1\editor.exe",
            r"C:\Apps\Editor\tools\editor.exe",
            r"C:\Apps\Editor\app-1\helper\editor.exe",
            r"C:\Apps\Editor\app-1\helper.exe",
        ] {
            assert!(
                !matches_agent_process(&editor, "editor.exe", path),
                "{path}"
            );
        }
        for path in [
            r"\\?\C:\APPS\Editor\editor.exe",
            r"c:/Apps/Editor/app-1.2.3/Editor.exe",
        ] {
            assert!(matches_agent_process(&editor, "editor.exe", path), "{path}");
        }
    }

    #[test]
    fn workbuddy_follows_its_bootstrap_to_its_own_versioned_runtime() {
        let entry = AgentEntry {
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            ..native_cli(
                "workbuddy",
                r"D:\Software\WorkBuddy\WorkBuddy.exe",
                "WorkBuddy.exe",
            )
        };
        let matches = |path: &str| {
            let name = Path::new(path).file_name().unwrap().to_str().unwrap();
            matches_agent_process(&entry, name, path)
        };
        for image in [
            r"D:\Software\WorkBuddy\WorkBuddy.exe",
            r"D:\Software\WorkBuddy\versions\5.12.3\WorkBuddy-app.exe",
            r"\\?\D:\SOFTWARE\WorkBuddy\versions\6.0.0-beta.1\WorkBuddy-App.exe",
        ] {
            assert!(matches(image), "{image}");
        }
        for image in [
            r"D:\Software\WorkBuddy-Other\versions\5.12.3\WorkBuddy-app.exe",
            r"C:\Software\WorkBuddy\versions\5.12.3\WorkBuddy-app.exe",
            r"D:\Software\WorkBuddy\WorkBuddy-app.exe",
            r"D:\Software\WorkBuddy\versions\tools\WorkBuddy-app.exe",
            r"D:\Software\WorkBuddy\versions\5.12.3\tools\WorkBuddy-app.exe",
            r"D:\Software\WorkBuddy\versions\5.12.3\node.exe",
            r"D:\Software\WorkBuddy\versions\5.12.3\sandbox-center.exe",
        ] {
            assert!(!matches(image), "{image}");
        }
        assert!(!matches_agent_process(&entry, "WorkBuddy-app.exe", ""));
    }

    #[test]
    fn explicit_working_dir_must_be_a_directory() {
        let temp = tempfile::tempdir().unwrap();
        let valid = temp.path().to_str().unwrap();
        let file = temp.path().join("file");
        std::fs::write(&file, b"").unwrap();
        for bad in [file, temp.path().join("missing")] {
            let bad = bad.to_str().unwrap();
            assert_eq!(
                working_directory(Some(bad), Some(valid)).unwrap_err(),
                format!("工作目录不存在或不是有效文件夹：{bad}")
            );
        }
        assert_eq!(
            working_directory(Some(&format!(" {valid} ")), None)
                .unwrap()
                .as_deref(),
            Some(valid)
        );
        for empty in [None, Some("  ")] {
            assert_eq!(
                working_directory(empty, Some(valid)).unwrap().as_deref(),
                Some(valid)
            );
            assert_eq!(
                working_directory(empty, Some(r".\nonexistent-saved-dir")).unwrap(),
                working_directory(None, None).unwrap()
            );
        }
    }

    #[test]
    fn windows_argument_quotes_and_backslashes() {
        for (input, expected) in [
            (
                r#"--profile "C:\My Data\Profile 1""#,
                vec!["--profile", r"C:\My Data\Profile 1"],
            ),
            (
                r#"--dir="C:\Program Files\Demo""#,
                vec![r"--dir=C:\Program Files\Demo"],
            ),
            (r"C:\Users\demo\file.txt", vec![r"C:\Users\demo\file.txt"]),
            (
                r#""C:\My Dir\\" plain\ \"quoted\" """#,
                vec![r"C:\My Dir\", r"plain\", "\"quoted\"", ""],
            ),
            ("\t \"\"  例子", vec!["", "例子"]),
            ("", vec![]),
        ] {
            assert_eq!(parse_windows_args(input).unwrap(), expected, "{input}");
        }
        for input in [r#"--bad "unclosed"#, r#"""#, r#""C:\My Dir\""#] {
            assert_eq!(
                parse_windows_args(input).unwrap_err(),
                "启动参数中存在未闭合的双引号，请检查配置"
            );
        }
    }

    #[test]
    fn claude_cli_excludes_desktop_and_its_bundled_cli() {
        let cli = native_cli(
            "claude-code",
            r"D:\Software\Claude Code\claude.exe",
            "claude.exe",
        );
        for path in [
            r"C:\Users\user\AppData\Local\AnthropicClaude\app-18.35363.2\claude.exe",
            r"C:\Users\user\AppData\Local\Claude-3p\claude-code\2.1.335\b4d854cb6e07\claude.exe",
            "",
        ] {
            assert!(!matches_agent_process(&cli, "claude.exe", path), "{path}");
        }
        assert!(matches_agent_process(
            &cli,
            "claude.exe",
            &cli.executable_path
        ));
    }

    #[test]
    fn agy_cli_excludes_same_named_binary_in_another_installation() {
        let cli = native_cli(
            "antigravity-cli",
            r"D:\Software\Google Antigravity CLI\agy.exe",
            "agy.exe",
        );
        assert!(!matches_agent_process(
            &cli,
            "agy.exe",
            r"C:\Programs\Antigravity\resources\agy.exe"
        ));
        assert!(!matches_agent_process(&cli, "agy.exe", ""));
        assert!(matches_agent_process(&cli, "agy.exe", &cli.executable_path));
    }

    #[test]
    fn native_cli_paths_accept_windows_prefix_case_and_separators() {
        let cli = native_cli(
            "claude-code",
            r"\\?\D:\Software\Claude Code\claude.exe",
            "claude.exe",
        );
        assert!(matches_agent_process(
            &cli,
            "CLAUDE.EXE",
            "d:/software/claude code/CLAUDE.EXE"
        ));
    }

    #[test]
    fn manually_added_native_cli_also_uses_its_path() {
        let mut cli = native_cli("custom", r"D:\Tools\agy.exe", "agy.exe");
        cli.signature_id = None;
        assert!(!matches_agent_process(&cli, "agy.exe", r"C:\Other\agy.exe"));
        assert!(matches_agent_process(&cli, "agy.exe", &cli.executable_path));
    }

    #[test]
    fn codex_cli_targets_only_the_terminal_pid_at_the_shared_exe_path() {
        let cli = native_cli(
            "codex-cli",
            r"C:\OpenAI\Codex\bin\hash\codex.exe",
            "codex.exe",
        );
        let desktop = (
            OsStr::new("ChatGPT.exe"),
            Some(Path::new(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_1_x64__id\app\ChatGPT.exe",
            )),
        );
        let shell = (OsStr::new("pwsh.exe"), None);
        let wrapper = (OsStr::new("node.exe"), None);
        let processes = [
            (101, vec![desktop]),                 // observed desktop app-server
            (102, vec![wrapper, desktop]),        // desktop service behind a wrapper
            (103, vec![wrapper, shell, desktop]), // CLI in a terminal opened from Desktop
            (104, vec![shell]),                   // regular terminal session
        ];
        let target_pids: Vec<_> = processes
            .into_iter()
            .filter_map(|(pid, parents)| {
                matches_process_with_ancestors(
                    &cli,
                    "codex.exe",
                    &cli.executable_path,
                    parents.into_iter(),
                )
                .then_some(pid)
            })
            .collect();
        assert_eq!(target_pids, [103, 104]);
    }

    #[test]
    fn codex_desktop_does_not_claim_a_terminal_cli_inside_the_store_package() {
        let mut desktop = native_cli(
            "codex-desktop",
            r"shell:AppsFolder\OpenAI.Codex!App",
            "ChatGPT.exe",
        );
        desktop.kind = AgentKind::Desktop;
        desktop.launch_mode = LaunchMode::Appx;
        assert!(matches_agent_process(
            &desktop,
            "ChatGPT.exe",
            r"C:\WindowsApps\OpenAI.Codex_1\app\ChatGPT.exe"
        ));
        assert!(!matches_agent_process(
            &desktop,
            "codex.exe",
            r"C:\WindowsApps\OpenAI.Codex_1\app\resources\codex.exe"
        ));
    }

    #[test]
    fn claude_desktop_still_matches_its_versioned_installation() {
        let mut desktop = native_cli(
            "claude-desktop",
            r"C:\Users\user\AppData\Local\AnthropicClaude\claude.exe",
            "claude.exe",
        );
        desktop.kind = AgentKind::Desktop;
        desktop.launch_mode = LaunchMode::Executable;
        assert!(matches_agent_process(
            &desktop,
            "claude.exe",
            r"C:\Users\user\AppData\Local\AnthropicClaude\app-18.35363.2\claude.exe"
        ));
        assert!(!matches_agent_process(
            &desktop,
            "claude.exe",
            r"D:\Software\Claude Code\claude.exe"
        ));
    }

    #[test]
    fn activity_history_debounces_busy_and_idle_transitions() {
        let mut h = ActivityHistory::default();
        assert_eq!(h.update(true), ActivityState::Idle);
        assert_eq!(h.update(true), ActivityState::Busy);
        // Single idle blip should not drop Busy state
        assert_eq!(h.update(false), ActivityState::Busy);
        assert_eq!(h.update(true), ActivityState::Busy);
        // Two consecutive idle samples return to Idle
        assert_eq!(h.update(false), ActivityState::Busy);
        assert_eq!(h.update(false), ActivityState::Idle);
    }
}

fn working_directory(
    explicit: Option<&str>,
    saved: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(dir) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if !Path::new(dir).is_dir() {
            return Err(format!("工作目录不存在或不是有效文件夹：{dir}"));
        }
        return Ok(Some(dir.to_owned()));
    }
    Ok(saved
        .map(str::trim)
        .filter(|dir| Path::new(dir).is_dir())
        .map(str::to_owned)
        .or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .filter(|dir| Path::new(dir).is_dir())
        }))
}

pub(crate) fn parse_windows_args(input: &str) -> Result<Vec<String>, String> {
    use windows_sys::Win32::{Foundation::LocalFree, UI::Shell::CommandLineToArgvW};
    if input.contains('\0') {
        return Err("启动参数中不能包含空字符".into());
    }
    // argv[0] has different quoting rules. A final, unquoted sentinel is a separate
    // argument exactly when the user's final quote is closed, even for runs of quotes.
    const END: &str = "__launcher_end__";
    let line: Vec<u16> = format!("launcher {input} {END}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut count = 0;
    let ptr = unsafe { CommandLineToArgvW(line.as_ptr(), &mut count) };
    if ptr.is_null() {
        return Err(format!(
            "无法解析启动参数：{}",
            std::io::Error::last_os_error()
        ));
    }
    struct Argv(*mut *mut u16);
    impl Drop for Argv {
        fn drop(&mut self) {
            unsafe {
                LocalFree(self.0.cast());
            }
        }
    }
    let argv = Argv(ptr);
    // CommandLineToArgvW owns one allocation with count NUL-terminated strings.
    let pointers = unsafe { std::slice::from_raw_parts(argv.0, count as usize) };
    let mut args = Vec::new();
    for &arg in pointers.iter().skip(1) {
        let mut len = 0;
        unsafe {
            while *arg.add(len) != 0 {
                len += 1;
            }
            args.push(String::from_utf16_lossy(std::slice::from_raw_parts(
                arg, len,
            )));
        }
    }
    if args.pop().as_deref() != Some(END) {
        return Err("启动参数中存在未闭合的双引号，请检查配置".into());
    }
    Ok(args)
}

pub fn start_agent(agent: &AgentEntry, override_dir: Option<String>) -> Result<(), String> {
    let work_dir = working_directory(override_dir.as_deref(), agent.working_dir.as_deref())?;

    match agent.launch_mode {
        LaunchMode::Appx => {
            Command::new("explorer.exe")
                .arg(&agent.executable_path)
                .spawn()
                .map_err(|e| format!("启动商店应用失败: {}", e))?;
        }
        LaunchMode::Executable => {
            let mut cmd = Command::new(&agent.executable_path);
            cmd.args(parse_windows_args(&agent.args)?);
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
            let escaped_exe = agent.executable_path.replace('\'', "''");
            let extra_args = if agent.args.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", agent.args.trim())
            };
            let ps_command = format!("& '{}'{}", escaped_exe, extra_args);
            let title = crate::windows::terminal_title(agent);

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
                        "-w",
                        "new",
                        "new-tab",
                        "--title",
                        &title,
                        "--suppressApplicationTitle",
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
                let command = format!(
                    "$Host.UI.RawUI.WindowTitle = '{}'; {}",
                    title.replace('\'', "''"),
                    ps_command
                );
                Command::new("conhost.exe")
                    .args(["powershell.exe", "-NoExit", "-Command", &command])
                    .current_dir(&dir)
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
        return Err(format!(
            "无法关闭 {}（部分进程可能正在运行于更高权限）",
            agent.name
        ));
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
