use super::*;
use crate::models::AgentKind;

#[test]
#[ignore = "交互式 UAC 验收，设置 LAUNCHER_UAC_EXE 后先取消再允许"]
fn interactive_elevation_fallback() {
    let exe = std::env::var("LAUNCHER_UAC_EXE").unwrap();
    let mut entry = native_cli("uac", &exe, "");
    entry.launch_mode = LaunchMode::Executable;
    entry.kind = AgentKind::Desktop;
    entry.working_dir = Some(Path::new(&exe).parent().unwrap().display().to_string());
    for cancel in [true, false] {
        let LaunchPlan::Program(mut cmd, admin) = LaunchPlan::prepare(&entry, None, false).unwrap()
        else {
            panic!()
        };
        let mut prompted = false;
        let result = elevation::spawn_target(&mut cmd, admin, || {
            prompted = true;
            eprintln!("收到 740，调用 runas，预期取消 = {cancel}");
        });
        assert!(prompted);
        if cancel {
            assert_eq!(result.unwrap_err(), "已取消管理员授权");
            eprintln!("已取消管理员授权");
        } else {
            let handle = result.unwrap();
            use windows_sys::Win32::{
                Foundation::WAIT_TIMEOUT,
                System::Threading::{GetProcessId, WaitForSingleObject},
            };
            assert_eq!(
                unsafe { WaitForSingleObject(handle.as_raw_handle(), 1500) },
                WAIT_TIMEOUT
            );
            eprintln!("目标正在运行，PID {}", unsafe {
                GetProcessId(handle.as_raw_handle())
            });
        }
    }
}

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
fn scripts_resolve_in_the_terminal_and_are_rejected_in_direct_mode() {
    let temp = tempfile::tempdir().unwrap();
    for extension in ["CMD", "bat", "Ps1"] {
        let script = temp.path().join(format!("test script.{extension}"));
        std::fs::write(&script, "").unwrap();
        let path = script.to_str().unwrap();
        assert!(is_script(path));
        assert_eq!(resolve_program(path, None, true).unwrap(), script);
        let mut agent = native_cli("example", path, "");
        agent.launch_mode = LaunchMode::Executable;
        assert!(matches!(LaunchPlan::prepare(&agent, None, false), Err(e) if e.contains("终端")));
    }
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
            working_directory(empty, Some(valid)).unwrap(),
            if empty.is_none() {
                Some(valid.into())
            } else {
                working_directory(None, None).unwrap()
            }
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
        (
            r"C:\Users\TestUser\file.txt",
            vec![r"C:\Users\TestUser\file.txt"],
        ),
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
        r"C:\Users\TestUser\AppData\Local\AnthropicClaude\app-18.35363.2\claude.exe",
        r"C:\Users\TestUser\AppData\Local\Claude-3p\claude-code\2.1.335\b4d854cb6e07\claude.exe",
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
        r"C:\Users\TestUser\AppData\Local\AnthropicClaude\claude.exe",
        "claude.exe",
    );
    desktop.kind = AgentKind::Desktop;
    desktop.launch_mode = LaunchMode::Executable;
    assert!(matches_agent_process(
        &desktop,
        "claude.exe",
        r"C:\Users\TestUser\AppData\Local\AnthropicClaude\app-18.35363.2\claude.exe"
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
    let image =
        r"\\?\C:\Program Files\WindowsApps\Claude_18.35363.2.0_x64__pzs8sxrjxfjjc\app\Claude.exe";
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
fn idle_stop_rechecks_shared_images_and_leaves_nonresponsive_processes_alive() {
    use crate::models::LauncherConfig;
    use std::sync::Mutex;

    let temp = tempfile::tempdir().unwrap();
    let exe = temp.path().join("idle fixture.exe");
    let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
    std::fs::copy(ping, &exe).unwrap();
    let mut first = native_cli("first", exe.to_str().unwrap(), "idle fixture.exe");
    first.kind = AgentKind::Desktop;
    first.launch_mode = LaunchMode::Executable;
    let mut alias = first.clone();
    alias.id = "alias".into();
    alias.executable_path = exe.canonicalize().unwrap().to_string_lossy().into_owned();
    alias.args = "--other-profile".into();
    let cfg = Mutex::new(LauncherConfig {
        agents: vec![first, alias],
        stop_all_whitelist: vec!["alias".into()],
        ..Default::default()
    });
    // A private, windowless fixture cannot answer WM_CLOSE. Keep it bounded
    // even if an assertion aborts the test, and never consult the user's proxy.
    let mut child = Command::new(&exe)
        .args(["-n", "25", "127.0.0.1"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut monitor = StatusMonitor::default();
    let sample = |monitor: &mut StatusMonitor| monitor.sample_statuses(&cfg.lock().unwrap().agents);
    assert!(sample(&mut monitor)[0].idle_token.is_none());
    let rows = (0..5)
        .find_map(|_| {
            thread::sleep(Duration::from_millis(1100));
            let rows = sample(&mut monitor);
            rows.iter()
                .all(|row| row.idle_token.is_some())
                .then_some(rows)
        })
        .expect("the windowless process should become idle");
    for row in &rows {
        assert_eq!(row.pids, [child.id()]);
    }
    let requested = HashMap::from([("first".into(), rows[0].idle_token.clone().unwrap())]);
    let mut stop = |revision, protected| {
        monitor
            .stop_idle(&cfg, revision, requested.clone(), |id, _| {
                protected && id == "alias"
            })
            .map(|result| serde_json::to_value(result).unwrap())
    };
    assert_eq!(stop(0, false).unwrap()["skipped"][0], "first");
    {
        let mut cfg = cfg.lock().unwrap();
        cfg.stop_all_whitelist.clear();
        cfg.revision += 1;
    }
    assert!(stop(0, false).is_err());
    assert_eq!(stop(1, true).unwrap()["skipped"][0], "first");
    let result = stop(1, false).unwrap();
    assert_eq!(result["stopped"], 0);
    assert_eq!(result["pending"][0], "first");
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn restart_preflight_and_shutdown_preserve_independent_new_processes() {
    let temp = tempfile::tempdir().unwrap();
    let exe = temp.path().join("独立测试程序.exe");
    let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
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
    assert!(restart_agent(&agent, Some(missing.clone()), || panic!()).is_err());
    agent.args.push('"');
    assert!(restart_agent(&agent, None, || panic!()).is_err());
    assert!(original.try_wait().unwrap().is_none());
    let targets = capture_targets(&agent).unwrap();
    assert!(targets.iter().any(|p| p.pid == original.id()));
    let mut independent = launch();
    assert_eq!(
        stop_targets(&targets, false, || false).unwrap(),
        StopOutcome::Cancelled
    );
    assert!(original.try_wait().unwrap().is_none());
    assert_eq!(
        stop_targets(&targets, false, || true).unwrap(),
        StopOutcome::Forced
    );
    assert!(original.try_wait().unwrap().is_some());
    assert!(independent.try_wait().unwrap().is_none());
    agent.args.pop();
    agent.working_dir = Some(missing);
    assert_eq!(
        restart_agent(&agent, None, || false).unwrap(),
        StopOutcome::Cancelled
    );
    assert!(independent.try_wait().unwrap().is_none());
    assert_eq!(capture_targets(&agent).unwrap().len(), 1);
    assert_eq!(
        restart_agent(&agent, None, || true).unwrap(),
        StopOutcome::Forced
    );
    assert!(independent.try_wait().unwrap().is_some());
    let restarted = capture_targets(&agent).unwrap();
    assert_eq!(restarted.len(), 1);
    assert_ne!(restarted[0].pid, independent.id());
    stop_targets(&restarted, true, || panic!()).unwrap();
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

#[test]
fn explorer_resolves_files_and_falls_back_only_to_a_real_parent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("示例 应用, v2.exe");
    std::fs::write(&path, []).unwrap();
    assert_eq!(explorer_target(&path).unwrap(), path);
    assert_eq!(explorer_target(dir.path()).unwrap(), dir.path());
    assert_eq!(
        explorer_target(&dir.path().join("lost.exe")).unwrap(),
        dir.path()
    );
    assert!(explorer_target(&dir.path().join("missing").join("gone.exe")).is_err());
    assert!(explorer_target(Path::new(r"shell:AppsFolder\Demo!App")).is_err());
    assert!(explorer_target(Path::new("unresolved")).is_err());
}

#[test]
fn agent_location_resolves_cli_without_running_commands() {
    let mut agent = native_cli("demo", "cmd.exe", "cmd.exe");
    assert!(agent_location(&agent).unwrap().is_file());
    agent.launch_mode = LaunchMode::Command;
    assert!(agent_location(&agent).is_err());
    agent.launch_mode = LaunchMode::Appx;
    assert!(agent_location(&agent).is_err());
}
