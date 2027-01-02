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
pub(crate) mod elevation;
mod idle;
use idle::ActivityHistory;
pub(crate) use idle::IdleStopResult;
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

pub(crate) fn installed_codex_cli(agent: &AgentEntry) -> Option<PathBuf> {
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
                .take(64)
                .map(|e| e.path().join("codex.exe"))
                .filter(|p| codex_version_path(p, root) && p.is_file())
                .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        })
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
        let path = PathBuf::from(&agent.executable_path);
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
        idle_token: None,
    }
}

pub fn get_agent_statuses(agents: &[AgentEntry]) -> Vec<AgentStatus> {
    let mut sys = System::new();
    refresh(&mut sys);
    agents.iter().map(|agent| status_for(&sys, agent)).collect()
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
                    let entry = self.history.entry(agent.id.clone()).or_default();
                    let (state, io_kbps) = entry.sample(&tree_pids, now, cpu_sum, has_worker_child);
                    status.idle_token.clone_from(&entry.token);
                    (state, (cpu_sum * 10.0).round() / 10.0, io_kbps)
                };

                status.activity = activity;
                status.cpu_percent = cpu_percent;
                status.io_kbps = io_kbps;
                status
            })
            .collect()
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
    // Some("") is a deliberate clear in the CLI picker. None means use saved settings.
    Ok(saved
        .filter(|_| explicit.is_none())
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

pub(crate) fn is_script(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|ext| {
        ["cmd", "bat", "ps1"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    })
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
    Program(Command, bool),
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
    fn prepare(
        agent: &AgentEntry,
        override_dir: Option<&str>,
        admin: bool,
    ) -> Result<Self, String> {
        let dir = working_directory(override_dir, agent.working_dir.as_deref())?.map(PathBuf::from);
        let path = agent.executable_path.trim();
        if path.is_empty() || path.contains('\0') {
            return Err("启动目标无效".into());
        }
        if agent.launch_mode == LaunchMode::Appx {
            if admin {
                return Err("商店应用由 Windows 激活".into());
            }
            parse_windows_args(&agent.args)?;
            return Ok(Self::Store(
                crate::store_app::StoreApp::prepare(path)?,
                agent.args.clone(),
            ));
        }
        let mut cmd = match agent.launch_mode {
            LaunchMode::Executable | LaunchMode::CliTerminal => {
                let cli = agent.launch_mode == LaunchMode::CliTerminal;
                if !cli && is_script(path) {
                    return Err("请编辑此条目，将脚本改为「终端中启动 (CLI)」".into());
                }
                let args = parse_windows_args(&agent.args)?;
                // A changed executable path is only a discovery hint. The user must
                // confirm it in the software page before launch uses the new target.
                let program = resolve_program(path, dir.as_deref(), cli)?;
                check_executable(&program)?;
                if cli {
                    return crate::cli::terminal_command(
                        agent,
                        program,
                        admin,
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
        Ok(Self::Program(cmd, admin))
    }

    fn launch(&mut self, restarting: bool) -> Result<(), String> {
        match self {
            Self::Terminal(terminal) => return terminal.launch(),
            Self::Program(cmd, admin) => {
                elevation::spawn_target(cmd, *admin, || {})?;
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

pub fn start_agent(
    agent: &AgentEntry,
    override_dir: Option<String>,
    admin: bool,
) -> Result<(), String> {
    LaunchPlan::prepare(agent, override_dir.as_deref(), admin)?.launch(false)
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
            ) != windows_sys::Win32::Foundation::WAIT_OBJECT_0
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

#[derive(Debug, PartialEq, serde::Serialize)]
pub enum StopOutcome {
    Closed,
    Forced,
    Cancelled,
}

fn stop_targets(
    targets: &[ProcessTarget],
    force: bool,
    confirm: impl FnOnce() -> bool,
) -> Result<StopOutcome, String> {
    if targets.is_empty() {
        return Ok(StopOutcome::Closed);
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
            return Ok(StopOutcome::Closed);
        }
        // Keep the original handles across the prompt, even if the user takes time to save.
        if !confirm() {
            return Ok(StopOutcome::Cancelled);
        }
    }
    for p in targets {
        p.terminate()?;
    }
    if wait(Duration::from_secs(4)) {
        Ok(StopOutcome::Forced)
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

pub fn stop_agent(
    agent: &AgentEntry,
    force: bool,
    confirm: impl FnOnce() -> bool,
) -> Result<StopOutcome, String> {
    stop_targets(&capture_targets(agent)?, force, confirm)
}

pub fn restart_agent(
    agent: &AgentEntry,
    override_dir: Option<String>,
    confirm: impl FnOnce() -> bool,
) -> Result<StopOutcome, String> {
    let mut plan = LaunchPlan::prepare(agent, override_dir.as_deref(), false)?;
    let outcome = stop_agent(agent, false, confirm)?;
    if outcome != StopOutcome::Cancelled {
        plan.launch(true)?;
    }
    Ok(outcome)
}

pub(crate) fn agent_location(agent: &AgentEntry) -> Result<PathBuf, String> {
    let path = agent.executable_path.trim();
    if agent.launch_mode == LaunchMode::Appx || path.starts_with("shell:") {
        return Err("商店应用没有可直接打开的程序位置".into());
    }
    if agent.launch_mode == LaunchMode::Command {
        return Err("自定义命令没有固定的程序位置".into());
    }
    if Path::new(path).is_absolute() {
        return Ok(path.into());
    }
    resolve_program(
        path,
        agent.working_dir.as_deref().map(Path::new),
        agent.launch_mode == LaunchMode::CliTerminal,
    )
}

fn explorer_target(path: &Path) -> Result<&Path, String> {
    if !path.is_absolute() {
        return Err("此入口没有可直接打开的本地位置".into());
    }
    if path.is_file() || path.is_dir() {
        return Ok(path);
    }
    path.parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| "程序和所在目录均不存在，请先修复路径".into())
}

pub(crate) fn open_in_explorer(path: &Path) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

    let target = explorer_target(path)?;
    if target.is_dir() {
        return Command::new("explorer.exe")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开目录失败：{e}"));
    }
    // Pass the full item ID so spaces, commas and non-ASCII names need no argument parsing.
    let _apartment = crate::store_app::Apartment::enter()?;
    let name = HSTRING::from(target.as_os_str());
    unsafe {
        let item = ILCreateFromPathW(&name);
        if item.is_null() {
            return Err("无法定位程序文件，请检查路径".into());
        }
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        result.map_err(|e| format!("打开所在位置失败：{e}"))
    }
}

#[cfg(test)]
mod tests;
