use crate::models::{ActivityState, AgentEntry, AgentKind, AgentStatus, LaunchMode, WindowState};
use crate::registry::{is_claude_desktop_image, CLAUDE_DESKTOP_APPX, CODEX_DESKTOP_APPX};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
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
    let mut parts = path.rsplit('\\');
    matches!(parts.next(), Some("chatgpt.exe" | "codex.exe"))
        && parts.next() == Some("app")
        && parts
            .next()
            .is_some_and(|package| package.starts_with("openai.codex_"))
        && parts.next() == Some("windowsapps")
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

    if agent.launch_mode == LaunchMode::CliTerminal
        && matches!(
            lower_proc_name.as_str(),
            "node.exe" | "powershell.exe" | "pwsh.exe" | "cmd.exe" | "python.exe" | "bun.exe"
        )
    {
        // The same interpreter can run multiple unrelated tools. The session helper owns its child.
        return false;
    }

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
    if agent.launch_mode == LaunchMode::Appx
        && agent
            .executable_path
            .eq_ignore_ascii_case(CLAUDE_DESKTOP_APPX)
    {
        return lower_proc_name == "claude.exe" && is_claude_desktop_image(&lower_proc_exe);
    }
    if agent.launch_mode == LaunchMode::CliTerminal
        && agent.signature_id.as_deref() == Some("claude-code")
    {
        return lower_proc_name == "claude.exe"
            && !lower_proc_exe.is_empty()
            && !is_claude_desktop_image(&lower_proc_exe);
    }

    // Special handling for Codex Appx (executable_path is shell:AppsFolder\..., actual exe is WindowsApps\OpenAI.Codex...\ChatGPT.exe)
    if agent.launch_mode == LaunchMode::Appx
        && agent
            .executable_path
            .eq_ignore_ascii_case(CODEX_DESKTOP_APPX)
    {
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
            // The Doubao shortcut starts a bootstrapper alongside its app directory.
            let doubao = agent.signature_id.as_deref() == Some("doubao")
                && target.ends_with("doubao.exe")
                && target
                    .parent()
                    .is_some_and(|dir| image == dir.join(r"app\doubao.exe"));
            return !lower_proc_exe.is_empty()
                && (doubao || squirrel_image(target, image) || workbuddy_image(target, image));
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

fn codex_version_path(path: &Path, root: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("codex.exe"))
        && path.parent().is_some_and(|dir| {
            dir.parent().is_some_and(|p| {
                normalized_executable(&p.to_string_lossy())
                    == normalized_executable(&root.to_string_lossy())
            }) && dir
                .file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        })
}

fn installed_codex_cli(agent: &AgentEntry) -> Option<PathBuf> {
    if agent.signature_id.as_deref() != Some("codex-cli")
        || agent.launch_mode != LaunchMode::CliTerminal
    {
        return None;
    }
    let target = Path::new(&agent.executable_path);
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"OpenAI\Codex\bin");
    let path = std::env::var_os("PATH").unwrap_or_default();
    replacement_codex_path(target, &root, std::env::split_paths(&path))
}

fn replacement_codex_path(
    target: &Path,
    root: &Path,
    search: impl Iterator<Item = PathBuf>,
) -> Option<PathBuf> {
    if !codex_version_path(target, root) || target.is_file() {
        return None;
    }
    search
        .map(|dir| dir.join("codex.exe"))
        .find(|p| codex_version_path(p, root) && p.is_file())
        .or_else(|| {
            std::fs::read_dir(root)
                .ok()?
                .flatten()
                .map(|e| e.path().join("codex.exe"))
                .filter(|p| codex_version_path(p, root) && p.is_file())
                .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        })
}

pub(crate) fn refresh_codex_path(agent: &mut AgentEntry) {
    if let Some(path) = installed_codex_cli(agent) {
        agent.executable_path = path.to_string_lossy().into_owned();
    }
}

pub(crate) fn cli_target_key(agent: &AgentEntry) -> String {
    if agent.signature_id.as_deref() == Some("codex-cli")
        && std::env::var_os("LOCALAPPDATA").is_some_and(|dir| {
            codex_version_path(
                Path::new(&agent.executable_path),
                &PathBuf::from(dir).join(r"OpenAI\Codex\bin"),
            )
        })
    {
        "OpenAI.Codex/versioned-cli".to_owned()
    } else {
        normalized_executable(&agent.executable_path)
    }
}

fn refresh(sys: &mut System) {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let Ok(helper) = std::env::current_exe() else {
        return;
    };
    let ids: Vec<_> = sys
        .processes()
        .iter()
        .filter(|(_, p)| {
            p.name()
                .eq_ignore_ascii_case(helper.file_name().unwrap_or_default())
        })
        .map(|(id, _)| *id)
        .collect();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ids),
        false,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::OnlyIfNotSet),
    );
}

fn status_for(sys: &System, agent: &AgentEntry) -> AgentStatus {
    let mut matching = agent.clone();
    if matching.launch_mode == LaunchMode::CliTerminal
        || matching.launch_mode == LaunchMode::Executable
    {
        let path =
            installed_codex_cli(agent).unwrap_or_else(|| PathBuf::from(&agent.executable_path));
        if path.is_absolute() {
            matching.executable_path = path
                .canonicalize()
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned();
        }
    }
    let mut pids = Vec::new();
    let mut owners = Vec::new();
    let mut memory_bytes = 0;
    let mut sessions = HashSet::new();
    if agent.launch_mode == LaunchMode::CliTerminal {
        let key = crate::cli::session_key(agent);
        if let Ok(helper) = std::env::current_exe() {
            for p in sys.processes().values() {
                if crate::cli::matches_session(p.cmd(), &key)
                    && p.exe().is_some_and(|exe| {
                        normalized_executable(&exe.to_string_lossy())
                            == normalized_executable(&helper.to_string_lossy())
                    })
                {
                    sessions.insert(p.pid());
                }
            }
        }
    }
    for p in sys.processes().values() {
        let exe = p.exe().unwrap_or(Path::new("")).to_string_lossy();
        let parents = || process_ancestors(sys, p);
        if !sessions.contains(&p.pid())
            && (!matches_process_with_ancestors(
                &matching,
                &p.name().to_string_lossy(),
                &exe,
                parents().map(|p| (p.name(), p.exe())),
            ) || (!sessions.is_empty() && parents().any(|p| sessions.contains(&p.pid()))))
        {
            continue;
        }
        pids.push(p.pid().as_u32());
        if matches!(
            agent.launch_mode,
            LaunchMode::CliTerminal | LaunchMode::Command
        ) {
            console_owners(sys, p, &mut owners);
        }
        memory_bytes += p.memory();
    }
    AgentStatus {
        id: agent.id.clone(),
        running: !pids.is_empty(),
        instance_count: if agent.launch_mode == LaunchMode::CliTerminal {
            pids.len()
        } else {
            usize::from(!pids.is_empty())
        },
        pids,
        console_owners: owners,
        memory_mb: memory_bytes / (1024 * 1024),
        window_state: WindowState::None,
        activity: ActivityState::Idle,
        cpu_percent: 0.0,
        io_kbps: 0,
    }
}

pub fn get_agent_statuses(agents: &[AgentEntry]) -> Vec<AgentStatus> {
    let mut sys = System::new();
    refresh(&mut sys);
    agents.iter().map(|agent| status_for(&sys, agent)).collect()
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
        Self {
            sys: System::new(),
            history: HashMap::new(),
        }
    }
}

impl StatusMonitor {
    pub fn sample_statuses(&mut self, agents: &[AgentEntry]) -> Vec<AgentStatus> {
        let now = Instant::now();
        refresh(&mut self.sys);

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
                let mut status = status_for(&self.sys, agent);
                let pids = &status.pids;
                let running = status.running;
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

                status.activity = activity;
                status.cpu_percent = cpu_percent;
                status.io_kbps = io_kbps;
                status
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
    fn doubao_recognizes_its_browser_process_within_the_same_installation() {
        let entry = AgentEntry {
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            ..native_cli("doubao", r"D:\Software\Doubao\Doubao.exe", "Doubao.exe")
        };
        assert!(matches_agent_process(
            &entry,
            "Doubao.exe",
            r"D:\Software\Doubao\app\Doubao.exe"
        ));
        for other in [
            r"C:\Other\app\Doubao.exe",
            r"D:\Software\Doubao\app\Doubao_proxy.exe",
            r"D:\Software\DoubaoIME\Doubao.exe",
        ] {
            assert!(!matches_agent_process(&entry, "Doubao.exe", other));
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
        let mut desktop = native_cli("codex-desktop", CODEX_DESKTOP_APPX, "ChatGPT.exe");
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
    fn claude_store_desktop_and_cli_claim_distinct_processes() {
        let cli = native_cli("claude-code", "claude.cmd", "claude.exe");
        let mut desktop = native_cli("claude-desktop", CLAUDE_DESKTOP_APPX, "claude.exe");
        desktop.kind = AgentKind::Desktop;
        desktop.launch_mode = LaunchMode::Appx;
        let image = r"\\?\C:\Program Files\WindowsApps\Claude_18.35363.2.0_x64__pzs8sxrjxfjjc\app\Claude.exe";
        let cli_image = r"D:\Tools\ClaudeCode\claude.exe";
        assert!(!matches_agent_process(&cli, "Claude.exe", image));
        assert!(matches_agent_process(&cli, "claude.exe", cli_image));
        for signature in [Some("claude-desktop".to_string()), None] {
            desktop.signature_id = signature;
            assert!(matches_agent_process(&desktop, "Claude.exe", image));
            assert!(!matches_agent_process(&desktop, "claude.exe", cli_image));
            assert!(!matches_agent_process(&desktop, "claude.exe", ""));
            assert!(!matches_agent_process(
                &desktop,
                "claude.exe",
                r"C:\WindowsApps\Claude_18_x64__pzs8sxrjxfjjc\app\resources\claude.exe"
            ));
        }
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

    #[test]
    fn restart_preflight_and_shutdown_preserve_independent_new_processes() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("独立测试程序.exe");
        let ping =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        std::fs::copy(ping, &exe).unwrap();
        let mut agent = native_cli("fixture", exe.to_str().unwrap(), "独立测试程序.exe");
        agent.kind = AgentKind::Custom;
        agent.launch_mode = LaunchMode::Executable;
        agent.args = "-n 25 127.0.0.1".into();
        let launch = || {
            Command::new(&exe)
                .args(["-n", "25", "127.0.0.1"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut original = launch();
        let missing = temp.path().join("moved").to_str().unwrap().to_owned();
        assert!(restart_agent(&agent, Some(missing.clone())).is_err());
        agent.args.push('"');
        assert!(restart_agent(&agent, None).is_err());
        assert!(original.try_wait().unwrap().is_none());
        let targets = capture_targets(&agent).unwrap();
        assert!(targets.iter().any(|p| p.pid == original.id()));
        let mut independent = launch();
        stop_targets(&targets, false).unwrap();
        assert!(original.try_wait().unwrap().is_some());
        assert!(independent.try_wait().unwrap().is_none());
        agent.args.pop();
        agent.working_dir = Some(missing);
        restart_agent(&agent, None).unwrap();
        assert!(independent.try_wait().unwrap().is_some());
        let restarted = capture_targets(&agent).unwrap();
        assert_eq!(restarted.len(), 1);
        assert_ne!(restarted[0].pid, independent.id());
        stop_targets(&restarted, true).unwrap();
    }

    #[test]
    fn legacy_retargeted_codex_card_only_owns_its_new_executable() {
        let mut entry = native_cli("codex-desktop", r"D:\Other\Editor.exe", "ChatGPT.exe");
        entry.kind = AgentKind::Desktop;
        entry.launch_mode = LaunchMode::Executable;
        crate::registry::repair_identity(&mut entry);
        assert!(entry.signature_id.is_none() && entry.process_names.is_empty());
        assert!(!matches_agent_process(
            &entry,
            "ChatGPT.exe",
            r"C:\WindowsApps\OpenAI.Codex_123\app\ChatGPT.exe"
        ));
        assert!(matches_agent_process(
            &entry,
            "Editor.exe",
            &entry.executable_path
        ));
    }

    #[test]
    fn missing_codex_version_resolves_within_the_same_installation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bin");
        let old = root.join(r"0000000000000000\codex.exe");
        let current = root.join(r"1111111111111111\codex.exe");
        let unrelated = dir.path().join("codex.exe");
        std::fs::create_dir_all(current.parent().unwrap()).unwrap();
        for path in [&current, &unrelated] {
            std::fs::write(path, []).unwrap();
        }
        let search = || [dir.path().to_owned(), current.parent().unwrap().to_owned()].into_iter();
        assert_eq!(
            replacement_codex_path(&old, &root, search()),
            Some(current.clone())
        );
        assert_eq!(
            replacement_codex_path(&old, &root, std::iter::empty()),
            Some(current.clone())
        );
        assert_eq!(replacement_codex_path(&current, &root, search()), None);
        assert_eq!(
            replacement_codex_path(&dir.path().join(r"custom\codex.exe"), &root, search()),
            None
        );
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

pub(crate) fn resolve_program(
    program: &str,
    dir: Option<&Path>,
    scripts: bool,
) -> Result<PathBuf, String> {
    let path = Path::new(program);
    let dirs: Vec<PathBuf> = if path.is_absolute() {
        vec![PathBuf::new()]
    } else if path.components().count() > 1 {
        vec![dir.unwrap_or(Path::new(".")).to_owned()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .collect()
    };
    let extensions: &[&str] = if scripts {
        &["exe", "cmd", "bat", "ps1", "com"]
    } else {
        &["exe", "com"]
    };
    for base in dirs {
        let file = base.join(path);
        if let Some(ext) = path.extension() {
            if extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)) && file.is_file() {
                return Ok(file);
            }
        } else {
            for ext in extensions {
                let candidate = file.with_extension(ext);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    Err(format!(
        "找不到可启动的程序：{program}。请检查条目路径或重新扫描。"
    ))
}

enum LaunchPlan {
    Program(Command),
    Terminal(crate::cli::TerminalLaunch),
    Store(crate::store_app::StoreApp, String),
}

fn check_executable(path: &Path) -> Result<(), String> {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    use windows_sys::Win32::Storage::FileSystem::{GetBinaryTypeW, FILE_ATTRIBUTE_REPARSE_POINT};
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && path
            .symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    {
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut kind = 0;
        if unsafe { GetBinaryTypeW(name.as_ptr(), &mut kind) } == 0 {
            return Err(format!(
                "该文件无法作为 Windows 程序启动：{}（{}）",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

impl LaunchPlan {
    fn prepare(agent: &AgentEntry, override_dir: Option<&str>) -> Result<Self, String> {
        let dir = working_directory(override_dir, agent.working_dir.as_deref())?.map(PathBuf::from);
        let path = agent.executable_path.trim();
        if path.is_empty() || path.contains('\0') {
            return Err("启动目标无效".into());
        }
        if agent.launch_mode == LaunchMode::Appx {
            parse_windows_args(&agent.args)?;
            return Ok(Self::Store(
                crate::store_app::StoreApp::prepare(path)?,
                agent.args.clone(),
            ));
        }
        let mut cmd = match agent.launch_mode {
            LaunchMode::Executable | LaunchMode::CliTerminal => {
                let cli = agent.launch_mode == LaunchMode::CliTerminal;
                let args = parse_windows_args(&agent.args)?;
                let program = match installed_codex_cli(agent) {
                    Some(p) => p,
                    None => resolve_program(path, dir.as_deref(), cli)?,
                };
                check_executable(&program)?;
                if cli {
                    return crate::cli::terminal_command(
                        agent,
                        program,
                        args,
                        dir.as_deref().unwrap_or(Path::new(".")),
                    )
                    .map(Self::Terminal);
                } else {
                    let mut cmd = Command::new(program);
                    cmd.args(args).creation_flags(DETACHED_PROCESS);
                    cmd
                }
            }
            LaunchMode::Command => {
                // This explicit mode is a user-authored shell command, unlike CLI arguments.
                let mut cmd = Command::new(resolve_program("cmd.exe", None, false)?);
                if agent.args.contains('\0') {
                    return Err("启动参数中不能包含空字符".into());
                }
                cmd.args([
                    "/C",
                    "start",
                    "",
                    "cmd.exe",
                    "/K",
                    &format!("{path} {}", agent.args),
                ])
                .creation_flags(CREATE_NO_WINDOW);
                cmd
            }
            LaunchMode::Appx => unreachable!(),
        };
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        Ok(Self::Program(cmd))
    }

    fn launch(&mut self, restarting: bool) -> Result<(), String> {
        match self {
            Self::Terminal(terminal) => return terminal.launch(),
            Self::Program(cmd) => {
                cmd.spawn().map_err(|e| {
                    format!("启动 {} 失败：{e}", cmd.get_program().to_string_lossy())
                })?;
            }
            Self::Store(app, args) => {
                for attempt in 0..=usize::from(restarting) {
                    let pid = match app.activate(args) {
                        Err(_) if restarting && attempt == 0 => {
                            thread::sleep(Duration::from_millis(350));
                            continue;
                        }
                        result => result?,
                    };
                    if !restarting {
                        break;
                    }
                    match ProcessTarget::open(pid) {
                        Ok(process)
                            if unsafe {
                                windows_sys::Win32::System::Threading::WaitForSingleObject(
                                    process.handle.as_raw_handle(),
                                    600,
                                )
                            } == windows_sys::Win32::Foundation::WAIT_TIMEOUT =>
                        {
                            return Ok(())
                        }
                        Err(e) if e.raw_os_error() != Some(87) => {
                            return Err(format!(
                                "Windows 已激活应用，但无法确认进程 {pid} 的状态：{e}"
                            ))
                        }
                        _ => (),
                    }
                    if attempt == 1 {
                        return Err("Windows 已接收商店应用启动请求，但应用进程随即退出".into());
                    }
                    thread::sleep(Duration::from_millis(300));
                }
            }
        }
        Ok(())
    }
}

pub fn start_agent(agent: &AgentEntry, override_dir: Option<String>) -> Result<(), String> {
    LaunchPlan::prepare(agent, override_dir.as_deref())?.launch(false)
}

struct ProcessTarget {
    pid: u32,
    handle: OwnedHandle,
    created: u64,
}
impl ProcessTarget {
    fn open(pid: u32) -> std::io::Result<Self> {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetProcessTimes, PROCESS_SYNCHRONIZE},
        };
        let raw = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut times = [FILETIME::default(); 4];
        if unsafe {
            GetProcessTimes(
                raw,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let created = ((times[0].dwHighDateTime as u64) << 32) | times[0].dwLowDateTime as u64;
        Ok(Self {
            pid,
            handle,
            created,
        })
    }
    fn alive(&self) -> bool {
        unsafe {
            windows_sys::Win32::System::Threading::WaitForSingleObject(
                self.handle.as_raw_handle(),
                0,
            ) == windows_sys::Win32::Foundation::WAIT_TIMEOUT
        }
    }
    fn terminate(&self) -> Result<(), String> {
        use windows_sys::Win32::System::Threading::{TerminateProcess, PROCESS_TERMINATE};
        if !self.alive() {
            return Ok(());
        }
        // Holding the original process object pins the PID until this operation completes.
        let raw = unsafe { OpenProcess(PROCESS_TERMINATE, 0, self.pid) };
        if !raw.is_null() {
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            if unsafe { TerminateProcess(handle.as_raw_handle(), 1) } != 0 {
                return Ok(());
            }
        }
        let err = std::io::Error::last_os_error();
        if self.alive() {
            Err(format!("无法结束进程 {}：{err}", self.pid))
        } else {
            Ok(())
        }
    }
}

fn stop_targets(targets: &[ProcessTarget], force: bool) -> Result<(), String> {
    if targets.is_empty() {
        return Ok(());
    }
    let wait = |limit| {
        let start = Instant::now();
        while targets.iter().any(ProcessTarget::alive) {
            if start.elapsed() >= limit {
                return false;
            }
            thread::sleep(Duration::from_millis(50));
        }
        true
    };
    if !force {
        crate::windows::request_close(
            &targets
                .iter()
                .filter(|p| p.alive())
                .map(|p| p.pid)
                .collect(),
        )?;
        if wait(Duration::from_millis(1200)) {
            return Ok(());
        }
    }
    for p in targets {
        p.terminate()?;
    }
    if wait(Duration::from_secs(4)) {
        Ok(())
    } else {
        Err("目标进程未能及时退出".into())
    }
}

fn capture_targets(agent: &AgentEntry) -> Result<Vec<ProcessTarget>, String> {
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        / 100
        + 116444736000000000;
    let mut sys = System::new();
    refresh(&mut sys);
    let roots: HashSet<_> = status_for(&sys, agent).pids.into_iter().collect();
    let protected = sys
        .process(sysinfo::Pid::from_u32(std::process::id()))
        .map(|p| {
            process_ancestors(&sys, p)
                .map(|p| p.pid())
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();
    let mut targets = Vec::new();
    for p in sys.processes().values() {
        let pid = p.pid().as_u32();
        // A launcher or terminal opened by a managed app can outlive its parent.
        // Never take our own process tree, or an unrelated interactive terminal, down with it.
        if pid == std::process::id() || (!roots.contains(&pid) && protected.contains(&p.pid())) {
            continue;
        }
        if !roots.contains(&pid) {
            let codex_server = agent.launch_mode == LaunchMode::Appx
                && agent
                    .executable_path
                    .eq_ignore_ascii_case(CODEX_DESKTOP_APPX)
                && p.name().eq_ignore_ascii_case("codex.exe")
                && desktop_owns_codex(process_ancestors(&sys, p).map(|a| (a.name(), a.exe())));
            // Desktop's own app-server can live outside the package. A standalone terminal
            // breaks ownership even when it launches the same copy of codex.exe.
            if (agent.launch_mode != LaunchMode::CliTerminal && !codex_server)
                || !process_ancestors(&sys, p)
                    .take_while(|a| a.pid().as_u32() != std::process::id())
                    .any(|a| roots.contains(&a.pid().as_u32()))
            {
                continue;
            }
        }
        match ProcessTarget::open(pid) {
            Ok(target)
                if (target.created as u128) <= cutoff
                    && target.created / 10_000_000 == p.start_time() + 11644473600 =>
            {
                targets.push(target)
            }
            Ok(_) => (),
            Err(e) if e.raw_os_error() == Some(87) => (), // Already exited.
            Err(e) => return Err(format!("无法核对 {} 的进程 {pid}：{e}", agent.name)),
        }
    }
    Ok(targets)
}

pub fn stop_agent(agent: &AgentEntry, force: bool) -> Result<(), String> {
    stop_targets(&capture_targets(agent)?, force)
}

pub fn restart_agent(agent: &AgentEntry, override_dir: Option<String>) -> Result<(), String> {
    let mut plan = LaunchPlan::prepare(agent, override_dir.as_deref())?;
    stop_agent(agent, false)?;
    plan.launch(true)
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
