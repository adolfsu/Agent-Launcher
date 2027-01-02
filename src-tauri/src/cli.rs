use crate::process::elevation::{spawn_target, CANCELLED};
use crate::{models::AgentEntry, process::cli_target_key};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{
        CreateEventW, OpenEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
        EVENT_MODIFY_STATE,
    },
};

const SESSION: &str = "--launcher-cli-session";

pub fn session_key(agent: &AgentEntry) -> String {
    let identity = format!("{}\0{}", agent.id, cli_target_key(agent));
    hex::encode(Sha256::digest(identity.as_bytes()))
}

pub fn matches_session(args: &[std::ffi::OsString], key: &str) -> bool {
    args.get(1).is_some_and(|v| v == SESSION) && args.get(2).is_some_and(|v| v == key)
}

fn ps_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn ps_encoded(s: &str) -> String {
    STANDARD.encode(
        s.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

#[derive(Serialize, Deserialize)]
struct Invocation {
    program: PathBuf,
    args: Vec<String>,
    started: String,
    #[serde(default)]
    admin: bool,
}

// npm's PowerShell 5 and batch shims forward through a second command-line parser.
// For the built-in Node CLIs, use the declared bin when the installed shim names it.
fn npm_bin(agent: &AgentEntry, shim: &Path) -> Option<PathBuf> {
    let (package, name) = match agent.signature_id.as_deref()? {
        "gemini-cli" => ("@google/gemini-cli", "gemini"),
        "qwen-cli" => ("@qwen-code/qwen-code", "qwen"),
        _ => return None,
    };
    if !shim
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("ps1") || v.eq_ignore_ascii_case("cmd"))
        || shim.metadata().ok()?.len() > 8192
    {
        return None;
    }
    let relative = format!("node_modules/{package}");
    let module = shim.parent()?.join(&relative);
    #[derive(Deserialize)]
    struct NpmPackage {
        bin: serde_json::Value,
    }
    let manifest: NpmPackage =
        serde_json::from_slice(&std::fs::read(module.join("package.json")).ok()?).ok()?;
    let entry = manifest
        .bin
        .as_str()
        .or_else(|| manifest.bin.get(name)?.as_str())?
        .trim_start_matches("./");
    if !Path::new(entry)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let script = std::fs::read_to_string(shim).ok()?.replace('\\', "/");
    let is_shim = script.contains(&format!("\"$basedir/{relative}/{entry}\" $args"))
        || script.contains(&format!("\"%dp0%/{relative}/{entry}\" %*"));
    let path = module.join(entry);
    (is_shim && path.is_file()).then_some(path)
}

fn event_name(id: &str) -> Vec<u16> {
    format!(r"Local\AgentLauncher.CLI.{id}")
        .encode_utf16()
        .chain([0])
        .collect()
}

pub(crate) struct TerminalLaunch {
    command: Command,
    started: OwnedHandle,
    failed: OwnedHandle,
    cancelled: OwnedHandle,
    prompting: OwnedHandle,
}

impl TerminalLaunch {
    pub fn launch(&mut self) -> Result<(), String> {
        self.command
            .spawn()
            .map_err(|e| format!("无法打开 CLI 终端：{e}"))?;
        let events = [
            self.started.as_raw_handle(),
            self.failed.as_raw_handle(),
            self.cancelled.as_raw_handle(),
            self.prompting.as_raw_handle(),
        ];
        let mut result = unsafe { WaitForMultipleObjects(4, events.as_ptr(), 0, 12_000) };
        if result == WAIT_OBJECT_0 + 3 {
            // A pending UAC prompt can outlast terminal startup. Wait for the target's outcome.
            result = unsafe { WaitForMultipleObjects(3, events.as_ptr(), 0, 180_000) };
        }
        match result {
            n if n == WAIT_OBJECT_0 + 2 => Err(CANCELLED.into()),
            WAIT_OBJECT_0 => Ok(()),
            n if n == WAIT_OBJECT_0 + 1 => Err("CLI 启动失败，具体错误已显示在终端中".into()),
            _ => Err("终端未确认 CLI 已启动，请检查终端中的错误提示".into()),
        }
    }
}

pub fn terminal_command(
    agent: &AgentEntry,
    mut program: PathBuf,
    admin: bool,
    mut args: Vec<String>,
    dir: &Path,
) -> Result<TerminalLaunch, String> {
    let shell = crate::process::resolve_program("powershell.exe", None, false)?;
    if let Some(entry) = npm_bin(agent, &program) {
        let adjacent = program.with_file_name("node.exe");
        program = if adjacent.is_file() {
            adjacent
        } else {
            crate::process::resolve_program("node.exe", None, false)?
        };
        args.insert(0, entry.to_string_lossy().into_owned());
    } else if program
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("ps1"))
    {
        use std::os::windows::process::CommandExt;
        let policy = Command::new(&shell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-ExecutionPolicy",
            ])
            .creation_flags(0x08000000)
            .output()
            .map_err(|e| e.to_string())?;
        if !policy.status.success()
            || String::from_utf8_lossy(&policy.stdout)
                .trim()
                .eq_ignore_ascii_case("Restricted")
        {
            return Err(
                "当前 PowerShell 执行策略不允许运行此脚本，请选择已安装的 EXE 或 CMD 入口".into(),
            );
        }
    }
    let helper = std::env::current_exe().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let event = |name: &str| {
        let raw = unsafe { CreateEventW(std::ptr::null(), 1, 0, event_name(name).as_ptr()) };
        if raw.is_null() {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
        }
    };
    let started = event(&id)?;
    let failed = event(&format!("{id}.failed"))?;
    let cancelled = event(&format!("{id}.cancelled"))?;
    let prompting = event(&format!("{id}.prompting"))?;
    let payload = STANDARD.encode(
        serde_json::to_vec(&Invocation {
            program,
            args,
            started: id,
            admin,
        })
        .map_err(|e| e.to_string())?,
    );
    let title = crate::windows::terminal_title(agent);
    let script = format!("$Host.UI.RawUI.WindowTitle = {}; Start-Process -Wait -NoNewWindow -FilePath {} -ArgumentList '{SESSION} {} {payload}'", ps_literal(&title), ps_literal(&helper.to_string_lossy()), session_key(agent));
    let mut cmd = if let Ok(wt) = crate::process::resolve_program("wt.exe", None, false) {
        let mut cmd = Command::new(wt);
        cmd.args([
            "-w",
            "new",
            "new-tab",
            "--suppressApplicationTitle",
            "--title",
            &title.replace(';', "\\;"),
            "-d",
        ])
        .arg(dir);
        cmd
    } else {
        Command::new(crate::process::resolve_program("conhost.exe", None, false)?)
    };
    cmd.arg(shell)
        .args([
            "-NoProfile",
            "-NoExit",
            "-EncodedCommand",
            &ps_encoded(&script),
        ])
        .current_dir(dir);
    if cmd
        .get_args()
        .map(|a| a.as_encoded_bytes().len() + 3)
        .sum::<usize>()
        >= 32_760
    {
        return Err("CLI 启动命令超过 Windows 长度限制".into());
    }
    Ok(TerminalLaunch {
        command: cmd,
        started,
        failed,
        cancelled,
        prompting,
    })
}

impl Invocation {
    fn command(&self) -> Command {
        if self
            .program
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ps1"))
        {
            // Array splatting keeps every script argument literal, including empty strings.
            let args = self
                .args
                .iter()
                .map(|a| ps_literal(a))
                .collect::<Vec<_>>()
                .join(",");
            let script = format!("$ErrorActionPreference = 'Stop'; $a = @({args}); & {} @a; if ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }}", ps_literal(&self.program.to_string_lossy()));
            let mut cmd = Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-EncodedCommand", &ps_encoded(&script)]);
            cmd
        } else {
            let mut cmd = Command::new(&self.program);
            cmd.args(&self.args);
            cmd
        }
    }
}

// The helper lives exactly as long as the tool. The surrounding interactive shell can
// stay open afterwards. Its PATH, current directory and console come from the terminal.
pub fn run_session() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(SESSION)) {
        return None;
    }
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
    let mut run = || -> Result<i32, String> {
        let data = args.nth(1).ok_or("缺少 CLI 启动信息")?;
        let bytes = STANDARD
            .decode(data.as_encoded_bytes())
            .map_err(|e| e.to_string())?;
        let invocation: Invocation = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let open = |name: &str| {
            let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event_name(name).as_ptr()) };
            if raw.is_null() {
                Err("CLI 启动请求已过期")
            } else {
                Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
            }
        };
        let started = open(&invocation.started)?;
        let failed = open(&format!("{}.failed", invocation.started))?;
        let cancelled = open(&format!("{}.cancelled", invocation.started))?;
        let prompting = open(&format!("{}.prompting", invocation.started))?;
        let result = invocation.run(&started, &prompting);
        if let Err(e) = &result {
            let event = if e == CANCELLED { &cancelled } else { &failed };
            unsafe {
                SetEvent(event.as_raw_handle());
            }
        }
        result
    };
    Some(run().unwrap_or_else(|e| {
        use std::io::Write;
        if let Ok(mut out) = File::options().write(true).open("CONOUT$") {
            let _ = writeln!(out, "{e}");
        }
        1
    }))
}

impl Invocation {
    fn run(&self, started: &OwnedHandle, prompting: &OwnedHandle) -> Result<i32, String> {
        let mut cmd = self.command();
        let output = || File::options().read(true).write(true).open("CONOUT$");
        cmd.stdin(Stdio::from(
            File::options()
                .read(true)
                .write(true)
                .open("CONIN$")
                .map_err(|e| e.to_string())?,
        ))
        .stdout(Stdio::from(output().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(output().map_err(|e| e.to_string())?));
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE};
        let child = spawn_target(&mut cmd, self.admin, || unsafe {
            SetEvent(prompting.as_raw_handle());
        })?;
        let wait = || {
            let mut code = 0;
            if unsafe { WaitForSingleObject(child.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0
                || unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(code as i32)
        };
        if unsafe { WaitForSingleObject(child.as_raw_handle(), 800) } == WAIT_OBJECT_0 {
            let status = wait()?;
            if status != 0 {
                return Err(format!("{} 启动后退出（{status}）", self.program.display()));
            }
        }
        unsafe {
            SetEvent(started.as_raw_handle());
        }
        // Ctrl+C is delivered to the interactive tool. Keep its session owner alive until wait finishes.
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 1);
        }
        wait()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn native_and_script_arguments_round_trip_as_data() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("read args.ps1");
        std::fs::write(
            &script,
            "[Console]::Write((ConvertTo-Json -InputObject $args -Compress))",
        )
        .unwrap();
        let values = vec![
            "",
            "two words",
            "a'b",
            "literal\"quote",
            "$env:PATH",
            "a;b",
            "end\\",
        ]
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
        let node = crate::process::resolve_program("node.exe", None, false).unwrap();
        for (program, mut args) in [
            (
                node,
                vec![
                    "-e".into(),
                    "process.stdout.write(JSON.stringify(process.argv.slice(1)))".into(),
                    "--".into(),
                ],
            ),
            (script, vec![]),
        ] {
            args.extend(values.iter().cloned());
            let mut cmd = Invocation {
                program,
                args,
                started: String::new(),
                admin: false,
            }
            .command();
            // Permit this test's local unsigned fixture only in the child; keep the user's policy intact.
            cmd.env("PSExecutionPolicyPreference", "RemoteSigned");
            let out = cmd.creation_flags(0x08000000).output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                serde_json::from_slice::<Vec<String>>(&out.stdout).unwrap(),
                values
            );
        }
    }
}
