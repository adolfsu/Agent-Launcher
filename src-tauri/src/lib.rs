mod audio_relay;
mod cli;
mod credentials;
mod folders;
mod icons;
mod models;
mod process;
mod proxy;
mod registry;
mod replacement;
mod scanner;
mod status;
mod storage;
mod store_app;
mod updater;
mod windows;
mod workspace;

use models::{AgentEntry, AgentFolder, LauncherConfig, ProxyConfig, ProxyStatus, ScanCandidate};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use uuid::Uuid;

const SILENT_START_ARG: &str = "--silent";

struct AppState {
    config: Mutex<LauncherConfig>,
    config_warning: Option<String>,
    backup_failed: bool,
    save_after_handoff: bool,
    // Cover both selecting the entries and changing their windows (including deletion).
    window_actions: Mutex<()>,
    status_monitor: status::StatusSampler,
    proxy_switch: tokio::sync::Mutex<()>,
}

impl AppState {
    fn save(&self, next: &LauncherConfig) -> Result<(), String> {
        if self.backup_failed {
            return Err(self
                .config_warning
                .clone()
                .unwrap_or_else(|| "原配置未备份，无法保存".into()));
        }
        storage::save_config(next)
    }

    fn change(&self, edit: impl FnOnce(&mut LauncherConfig)) -> Result<LauncherConfig, String> {
        self.try_change(|next| {
            edit(next);
            Ok(())
        })
    }

    fn try_change(
        &self,
        edit: impl FnOnce(&mut LauncherConfig) -> Result<(), String>,
    ) -> Result<LauncherConfig, String> {
        let mut cfg = self.config.lock().unwrap();
        let mut next = cfg.clone();
        edit(&mut next)?;
        next.revision = cfg.revision.checked_add(1).ok_or("配置版本已超出范围")?;
        self.save(&next)?;
        *cfg = next.clone();
        Ok(next)
    }

    fn agent(&self, id: &str) -> Result<AgentEntry, String> {
        self.config
            .lock()
            .unwrap()
            .agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| "未找到该软件".to_string())
    }

    fn hide_all(&self) -> Result<usize, String> {
        let _action = self.window_actions.lock().unwrap();
        let agents = self.config.lock().unwrap().agents.clone();
        windows::hide_all(&agents)
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.emit("workspace-shown", ());
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        let is_focused = window.is_focused().unwrap_or(false);

        if is_visible && !is_minimized && is_focused {
            let _ = window.hide();
            let _ = window.emit("workspace-hidden", ());
        } else {
            let _ = window.show();
            let _ = window.emit("workspace-shown", ());
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }
}

fn register_shortcut(app: &AppHandle, value: &str, hide_all: bool) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(value, move |app, _, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if hide_all {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(err) = app.state::<AppState>().hide_all() {
                        let _ = app.emit("window-action-error", err);
                    }
                });
            } else {
                toggle_main_window(app);
            }
        })
        .map_err(|e| format!("无法注册快捷键「{value}」（可能已被占用）：{e}"))
}

fn apply_shortcuts(app: &AppHandle, cfg: &LauncherConfig) -> Result<(), String> {
    app.global_shortcut()
        .unregister_all()
        .map_err(|e| e.to_string())?;
    // Register independently: at startup an occupied key must not disable the other action.
    let mut errors = Vec::new();
    for (key, hide) in [(&cfg.toggle_shortcut, false), (&cfg.hide_shortcut, true)] {
        if let Some(value) = key {
            if let Err(err) = register_shortcut(app, value, hide) {
                errors.push(err);
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

#[tauri::command]
fn get_config(state: State<AppState>) -> LauncherConfig {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
fn get_config_warning(state: State<AppState>) -> Option<String> {
    state.config_warning.clone()
}

#[tauri::command]
async fn get_agent_icons(
    state: State<'_, AppState>,
    cache: State<'_, icons::IconCache>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let agents = state.config.lock().unwrap().agents.clone();
    let cache = cache.inner().clone();
    tauri::async_runtime::spawn_blocking(move || icons::collect_agent_icons(&agents, &cache))
        .await
        .map_err(|e| format!("提取软件图标失败: {e}"))
}

#[tauri::command]
async fn get_statuses(state: State<'_, AppState>) -> Result<status::Overview, String> {
    let agents = state.config.lock().unwrap().agents.clone();
    let rows = state.status_monitor.get(agents).await?;
    Ok(status::Overview::new(rows))
}

#[tauri::command]
async fn set_agent_window(app: AppHandle, id: String, show: bool) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _action = state.window_actions.lock().unwrap();
        windows::set_agent_window(&state.agent(&id)?, show)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn hide_all_windows(app: AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().hide_all())
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_system_report(state: State<'_, AppState>) -> Result<scanner::ScanReport, String> {
    let cfg = state.config.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || scanner::scan_agents(&cfg.scan_dirs, &cfg.agents))
        .await
        .map_err(|e| format!("扫描系统失败: {e}"))?
}

#[tauri::command]
async fn scan_system(state: State<'_, AppState>) -> Result<Vec<ScanCandidate>, String> {
    scan_system_report(state)
        .await
        .map(|report| report.candidates)
}

#[tauri::command]
async fn get_software_catalog(
    scan: bool,
    incremental: Option<bool>,
    state: State<'_, AppState>,
) -> Result<workspace::SoftwareCatalog, String> {
    let agents = state.config.lock().unwrap().agents.clone();
    tauri::async_runtime::spawn_blocking(move || {
        workspace::software_catalog(&agents, scan, incremental.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("读取软件目录失败：{e}"))?
}

#[tauri::command]
async fn confirm_agent_path(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    path: Option<String>,
) -> Result<LauncherConfig, String> {
    use tauri_plugin_dialog::DialogExt;
    let old = state.agent(&id)?;
    let manual = path.is_none();
    let candidate = match path {
        Some(p) => p,
        None => app
            .dialog()
            .file()
            .add_filter("程序", &["exe", "bat", "cmd"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .ok_or("已取消改址")?
            .to_string_lossy()
            .into_owned(),
    };
    if candidate.is_empty() || !std::path::Path::new(&candidate).is_file() {
        return Err("候选路径不存在，未修改原记录".into());
    }
    if !manual
        && !workspace::agent_path_candidates(&old)
            .iter()
            .any(|value| value.eq_ignore_ascii_case(&candidate))
    {
        return Err("候选路径未通过来源核对，请重新扫描后再确认".into());
    }
    process::resolve_program(
        &candidate,
        None,
        old.launch_mode == models::LaunchMode::CliTerminal,
    )?;
    if !workspace::confirm(&app, &old.name, &old.executable_path, &candidate, &old.args) {
        return Err("已取消改址".into());
    }
    let _action = state.window_actions.lock().unwrap();
    state.try_change(|cfg| {
        let Some(agent) = cfg.agents.iter_mut().find(|agent| agent.id == id) else {
            return Err("未找到该 Agent".into());
        };
        if *agent != old {
            return Err("原记录已变化，请刷新".into());
        }
        windows::restore_hidden_windows(agent)?;
        agent.executable_path = candidate.clone();
        if registry::target_changed(&old, agent) {
            let inherited = agent.process_names.clone();
            registry::clear_identity(agent, &inherited);
        }
        Ok(())
    })
}

impl From<ScanCandidate> for AgentEntry {
    fn from(cand: ScanCandidate) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: cand.name,
            signature_id: cand.signature_id,
            kind: cand.kind,
            launch_mode: cand.launch_mode,
            executable_path: cand.executable_path,
            args: cand.args,
            working_dir: cand.working_dir,
            process_names: cand.process_names,
            description: cand.description,
            tags: cand.tags,
            pinned: false,
            is_auto_detected: true,
        }
    }
}

#[tauri::command]
fn import_candidates(
    state: State<AppState>,
    candidates: Vec<ScanCandidate>,
) -> Result<LauncherConfig, String> {
    state.change(|cfg| {
        for cand in candidates {
            let exists = cfg.agents.iter().any(|a| {
                a.executable_path
                    .eq_ignore_ascii_case(&cand.executable_path)
                    || (a.signature_id.is_some() && a.signature_id == cand.signature_id)
            });
            if !exists {
                cfg.agents.push(cand.into());
            }
        }
    })
}

#[tauri::command]
fn upsert_agent(state: State<AppState>, mut agent: AgentEntry) -> Result<LauncherConfig, String> {
    if agent.launch_mode == models::LaunchMode::Executable
        && process::is_script(agent.executable_path.trim())
    {
        return Err("脚本需要选择「终端中启动 (CLI)」".into());
    }
    let _action = state.window_actions.lock().unwrap();
    state.try_change(|cfg| {
        if agent.id.trim().is_empty() {
            agent.id = Uuid::new_v4().to_string();
        }
        if let Some(existing) = cfg.agents.iter_mut().find(|a| a.id == agent.id) {
            if registry::target_changed(existing, &agent) {
                windows::restore_hidden_windows(existing)?;
                if existing.signature_id.is_some() || existing.is_auto_detected {
                    registry::clear_identity(&mut agent, &existing.process_names);
                }
            }
            *existing = agent;
        } else {
            cfg.agents.push(agent);
        }
        Ok(())
    })
}

#[tauri::command]
async fn delete_agent(app: AppHandle, id: String) -> Result<LauncherConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _action = state.window_actions.lock().unwrap();
        let agent = {
            let cfg = state.config.lock().unwrap();
            let Some(agent) = cfg.agents.iter().find(|a| a.id == id) else {
                return Ok(cfg.clone());
            };
            agent.clone()
        };
        windows::restore_hidden_windows(&agent)?;
        state.change(|cfg| {
            cfg.agents.retain(|a| a.id != id);
            for folder in &mut cfg.folders {
                folder.agent_ids.retain(|aid| aid != &id);
            }
            cfg.stop_all_whitelist.retain(|aid| aid != &id);
            if cfg.proxy_config.vpn_agent_id.as_deref() == Some(id.as_str()) {
                cfg.proxy_config.vpn_agent_id = None;
            }
        })
    })
    .await
    .map_err(|e| format!("恢复窗口并移除条目失败: {e}"))?
}

#[tauri::command]
fn toggle_pin(state: State<AppState>, id: String) -> Result<LauncherConfig, String> {
    state.change(|cfg| {
        if let Some(agent) = cfg.agents.iter_mut().find(|a| a.id == id) {
            agent.pinned = !agent.pinned;
        }
    })
}

#[tauri::command]
fn toggle_stop_whitelist(state: State<AppState>, id: String) -> Result<LauncherConfig, String> {
    state.change(|cfg| {
        if cfg
            .stop_all_whitelist
            .iter()
            .any(|existing| existing == &id)
        {
            cfg.stop_all_whitelist.retain(|existing| existing != &id);
        } else if cfg.agents.iter().any(|a| a.id == id) {
            cfg.stop_all_whitelist.push(id);
        }
        let cleaned = models::normalize_stop_whitelist(
            std::mem::take(&mut cfg.stop_all_whitelist),
            &cfg.agents,
        );
        cfg.stop_all_whitelist = cleaned;
    })
}

#[tauri::command]
fn update_scan_dirs(
    state: State<AppState>,
    scan_dirs: Vec<String>,
) -> Result<LauncherConfig, String> {
    state.change(|cfg| cfg.scan_dirs = scan_dirs)
}

#[tauri::command]
fn get_autostart_enabled(app: AppHandle) -> Result<bool, String> {
    Ok(autostart::Registration::read(&app)?.current())
}

mod autostart {
    use super::{process, AppHandle, ManagerExt, SILENT_START_ARG};
    use std::{io, path::Path, ptr};
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    };

    // The existing windows-sys feature set doesn't expose Win32_System_Registry.
    // These Advapi32 APIs return Win32 error codes directly (not GetLastError).
    type Hkey = *mut std::ffi::c_void;
    const HKEY_CURRENT_USER: Hkey = -2147483647isize as Hkey;
    const HKEY_LOCAL_MACHINE: Hkey = -2147483646isize as Hkey;
    const KEY_QUERY_VALUE: u32 = 1;
    const REG_SZ: u32 = 1;
    const REG_BINARY: u32 = 3;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            root: Hkey,
            path: *const u16,
            options: u32,
            access: u32,
            key: *mut Hkey,
        ) -> u32;
        fn RegQueryValueExW(
            key: Hkey,
            name: *const u16,
            reserved: *const u32,
            kind: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> u32;
        fn RegCloseKey(key: Hkey) -> u32;
        fn RegSetKeyValueW(
            root: Hkey,
            path: *const u16,
            name: *const u16,
            kind: u32,
            data: *const std::ffi::c_void,
            size: u32,
        ) -> u32;
        fn RegDeleteKeyValueW(root: Hkey, path: *const u16, name: *const u16) -> u32;
        #[cfg(test)]
        fn RegDeleteKeyW(root: Hkey, path: *const u16) -> u32;
    }

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVAL: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain([0]).collect()
    }
    fn missing(code: u32) -> bool {
        matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
    }
    fn check(code: u32) -> io::Result<()> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Value {
        kind: u32,
        bytes: Vec<u8>,
    }

    impl Value {
        fn string(s: &str) -> Self {
            Self {
                kind: REG_SZ,
                bytes: wide(s).into_iter().flat_map(u16::to_le_bytes).collect(),
            }
        }
        fn command(&self) -> Option<String> {
            if self.kind != REG_SZ || !self.bytes.len().is_multiple_of(2) {
                return None;
            }
            let mut text: Vec<_> = self
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect();
            while text.last() == Some(&0) {
                text.pop();
            }
            String::from_utf16(&text).ok()
        }
    }

    // Opened handles are always closed; the predefined hive handles are borrowed.
    struct Key(Hkey);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn read_value(hive: Hkey, subkey: &str, name: &str) -> io::Result<Option<Value>> {
        let mut key = ptr::null_mut();
        let code =
            unsafe { RegOpenKeyExW(hive, wide(subkey).as_ptr(), 0, KEY_QUERY_VALUE, &mut key) };
        if missing(code) {
            return Ok(None);
        }
        check(code)?;
        let key = Key(key);
        let name = wide(name);
        let mut kind = 0;
        let mut bytes = Vec::new();
        loop {
            let mut len = bytes.len() as u32;
            let data = if bytes.is_empty() {
                ptr::null_mut()
            } else {
                bytes.as_mut_ptr()
            };
            let code = unsafe {
                RegQueryValueExW(key.0, name.as_ptr(), ptr::null(), &mut kind, data, &mut len)
            };
            if missing(code) {
                return Ok(None);
            }
            if code != ERROR_MORE_DATA {
                check(code)?;
            }
            if code == ERROR_SUCCESS && len as usize <= bytes.len() {
                bytes.truncate(len as usize);
                return Ok(Some(Value { kind, bytes }));
            }
            bytes.resize(len as usize, 0);
        }
    }

    fn write_value(hive: Hkey, subkey: &str, name: &str, value: Option<&Value>) -> io::Result<()> {
        let (key, name) = (wide(subkey), wide(name));
        if let Some(v) = value {
            check(unsafe {
                RegSetKeyValueW(
                    hive,
                    key.as_ptr(),
                    name.as_ptr(),
                    v.kind,
                    v.bytes.as_ptr().cast(),
                    v.bytes.len() as u32,
                )
            })
        } else {
            let code = unsafe { RegDeleteKeyValueW(hive, key.as_ptr(), name.as_ptr()) };
            if missing(code) {
                Ok(())
            } else {
                check(code)
            }
        }
    }

    fn command_matches(value: &str, exe: &Path) -> bool {
        let Ok(args) = process::parse_windows_args(value) else {
            return false;
        };
        args.len() == 2
            && args[1] == SILENT_START_ARG
            && process::normalized_executable(&args[0])
                == process::normalized_executable(&exe.to_string_lossy())
    }

    struct Scope {
        hive: Hkey,
        run: Option<Value>,
        approval: Option<Value>,
    }
    pub(super) struct Registration {
        name: String,
        exe: std::path::PathBuf,
        scopes: Vec<Scope>,
        pub(super) enabled: bool,
    }

    impl Registration {
        pub(super) fn read(app: &AppHandle) -> Result<Self, String> {
            // tauri-plugin-autostart 2.7 uses package_info().name. Its Dynamic
            // Windows mode may have registered an elevated copy under HKLM.
            let name = app.package_info().name.clone();
            let enabled = app
                .autolaunch()
                .is_enabled()
                .map_err(|e| format!("读取开机启动状态失败：{e}"))?;
            let exe = std::env::current_exe().map_err(|e| format!("读取启动器路径失败：{e}"))?;
            if !exe.is_file() {
                return Err("当前启动器文件不存在，无法核对开机启动路径".into());
            }
            let mut scopes = Vec::new();
            for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                let read = |key| {
                    read_value(hive, key, &name).map_err(|e| format!("读取开机启动注册表失败：{e}"))
                };
                scopes.push(Scope {
                    hive,
                    run: read(RUN)?,
                    approval: read(APPROVAL)?,
                });
            }
            Ok(Self {
                name,
                exe,
                enabled,
                scopes,
            })
        }

        pub(super) fn current(&self) -> bool {
            self.enabled
                && self.scopes.iter().any(|s| s.run.is_some())
                && self.scopes.iter().filter_map(|s| s.run.as_ref()).all(|v| {
                    v.command()
                        .is_some_and(|cmd| command_matches(&cmd, &self.exe))
                })
        }

        pub(super) fn apply_autostart(
            &self,
            enabled: bool,
            save: impl FnOnce() -> Result<(), String>,
        ) -> Result<(), String> {
            if (enabled && self.current()) || (!enabled && !self.enabled) {
                return save();
            }
            let has_run = self.scopes.iter().any(|s| s.run.is_some());
            let expected = Value::string(&format!("\"{}\" {SILENT_START_ARG}", self.exe.display()));
            let mut changes = Vec::new();
            for scope in &self.scopes {
                // New registrations belong to this user. Repair existing values in place.
                if scope.run.is_some() || (!has_run && enabled && scope.hive == HKEY_CURRENT_USER) {
                    let next = enabled.then_some(&expected);
                    if scope.run.as_ref() != next {
                        changes.push((scope.hive, RUN, scope.run.as_ref(), next));
                    }
                }
            }
            let approved = Value {
                kind: REG_BINARY,
                bytes: vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            };
            if enabled && !self.enabled {
                // Only an explicit enable may clear a Task Manager disable override.
                for scope in &self.scopes {
                    if let Some(v) = &scope.approval {
                        if v.bytes.len() >= 8 && v.bytes.iter().rev().take(8).any(|b| *b != 0) {
                            changes.push((scope.hive, APPROVAL, Some(v), Some(&approved)));
                        }
                    }
                }
            }
            apply_changes(&self.name, &changes, save)
        }
    }

    type Edit<'a> = (Hkey, &'a str, Option<&'a Value>, Option<&'a Value>);
    fn apply_changes(
        name: &str,
        edits: &[Edit<'_>],
        save: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let mut done = 0;
        let result = edits
            .iter()
            .try_for_each(|&(hive, key, _, after)| {
                write_value(hive, key, name, after)
                    .map_err(|e| format!("更新开机启动注册表失败：{e}"))?;
                done += 1;
                Ok(())
            })
            .and_then(|_| save());
        result.map_err(|mut err| {
            for &(hive, key, before, _) in edits[..done].iter().rev() {
                if let Err(e) = write_value(hive, key, name, before) {
                    err.push_str(&format!("；恢复开机启动注册表失败：{e}"));
                }
            }
            err
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn checks_complete_current_exe_and_silent_argument() {
            let exe = Path::new(r"C:\New Folder\Agent.exe");
            assert!(command_matches(
                r#""c:\NEW FOLDER\agent.exe" "--silent""#,
                exe
            ));
            assert!(command_matches(
                r"C:\NEW\AGENT.EXE --silent",
                Path::new(r"c:\New\Agent.exe")
            ));
            for bad in [
                r#""C:\Old Folder\Agent.exe" --silent"#,
                r#""C:\New Folder\Agent.exe""#,
                r#""C:\New Folder\Agent.exe" --silent-extra"#,
                r#"C:\New Folder\Agent.exe --silent"#,
            ] {
                assert!(!command_matches(bad, exe), "{bad}");
            }
        }

        #[test]
        fn failed_settings_save_restores_original_registry_values() {
            let key = format!(r"Software\AgentLauncher-UnitTest-{}", uuid::Uuid::new_v4());
            struct Cleanup(Vec<u16>);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    unsafe {
                        RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr());
                    }
                }
            }
            let _cleanup = Cleanup(wide(&key));
            let name = "fixture";
            let old = Value::string(r#""C:\Old\app.exe" --silent"#);
            let new = Value::string(r#""C:\New\app.exe" --silent"#);
            write_value(HKEY_CURRENT_USER, &key, name, Some(&old)).unwrap();
            let edits = [(HKEY_CURRENT_USER, key.as_str(), Some(&old), Some(&new))];
            let result = apply_changes(name, &edits, || {
                assert_eq!(
                    read_value(HKEY_CURRENT_USER, &key, name).unwrap(),
                    Some(new.clone())
                );
                Err("模拟配置保存失败".into())
            });
            assert!(result.is_err());
            assert_eq!(
                read_value(HKEY_CURRENT_USER, &key, name).unwrap(),
                Some(old)
            );
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsInput {
    shortcut: Option<String>,
    hide_shortcut: Option<String>,
    autostart: bool,
    auto_check_update: Option<bool>,
    audio_relay: Option<audio_relay::Settings>,
    proxy_config: Option<ProxyConfig>,
    stop_all_whitelist: Option<Vec<String>>,
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<AppState>,
    settings: SettingsInput,
) -> Result<LauncherConfig, String> {
    let SettingsInput {
        shortcut,
        hide_shortcut,
        autostart,
        auto_check_update,
        audio_relay,
        proxy_config,
        stop_all_whitelist,
    } = settings;
    let mut cfg = state.config.lock().unwrap();
    let normalize = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let mut next = cfg.clone();
    next.revision = cfg.revision.checked_add(1).ok_or("配置版本已超出范围")?;
    if let Some(proxy) = proxy_config {
        next.proxy_config = edited_proxy_config(proxy, &cfg.proxy_config)?;
    }
    if let Some(auto) = auto_check_update {
        next.auto_check_update = auto;
    }
    if let Some(settings) = audio_relay {
        next.audio_relay = settings;
    }
    if let Some(whitelist) = stop_all_whitelist {
        next.stop_all_whitelist = models::normalize_stop_whitelist(whitelist, &next.agents);
    }
    next.toggle_shortcut = normalize(shortcut);
    next.hide_shortcut = normalize(hide_shortcut);
    if let (Some(panel), Some(hide)) = (&next.toggle_shortcut, &next.hide_shortcut) {
        let parse = |key: &str| {
            key.parse::<Shortcut>()
                .map_err(|e| format!("无效快捷键「{key}」：{e}"))
        };
        if parse(panel)? == parse(hide)? {
            return Err("面板和隐藏全部需要使用不同的快捷键".into());
        }
    }
    let previous_autostart = autostart::Registration::read(&app)?;

    if let Err(mut err) = apply_shortcuts(&app, &next) {
        if let Err(e) = apply_shortcuts(&app, &cfg) {
            err.push_str(&format!("；恢复快捷键失败：{e}"));
        }
        return Err(err);
    }

    // Persist only after both system settings succeed, and restore them on failure.
    let result = previous_autostart.apply_autostart(autostart, || state.save(&next));
    if let Err(mut err) = result {
        if let Err(restore_err) = apply_shortcuts(&app, &cfg) {
            err.push_str(&format!("；恢复快捷键失败: {}", restore_err));
        }
        return Err(err);
    }
    if cfg.audio_relay != next.audio_relay {
        app.state::<audio_relay::Monitor>()
            .configure(next.audio_relay);
    }
    *cfg = next;
    Ok(cfg.clone())
}

#[tauri::command]
fn set_skipped_version(
    state: State<AppState>,
    version: Option<String>,
) -> Result<LauncherConfig, String> {
    state.change(|next| {
        next.skipped_version = version
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    })
}

#[tauri::command]
fn set_shortcut_suspended(
    app: AppHandle,
    state: State<AppState>,
    suspended: bool,
) -> Result<(), String> {
    if suspended {
        app.global_shortcut()
            .unregister_all()
            .map_err(|e| e.to_string())?;
    } else {
        let cfg = state.config.lock().unwrap();
        apply_shortcuts(&app, &cfg)?;
    }
    Ok(())
}

#[tauri::command]
fn shortcut_warning(app: AppHandle, state: State<AppState>) -> Option<String> {
    let cfg = state.config.lock().unwrap();
    let mut keys = std::collections::HashSet::new();
    for (action, key) in [
        ("唤起启动器", &cfg.toggle_shortcut),
        ("隐藏受管窗口", &cfg.hide_shortcut),
    ] {
        let Some(value) = key else { continue };
        if !app.global_shortcut().is_registered(value.as_str())
            || !value
                .parse::<Shortcut>()
                .is_ok_and(|key| keys.insert(key.id()))
        {
            return Some(format!(
                "{action}快捷键「{value}」未生效，可从托盘打开启动器。请改键后保存"
            ));
        }
    }
    None
}

#[tauri::command]
fn get_config_file_path() -> String {
    storage::config_path().to_string_lossy().to_string()
}

#[tauri::command]
async fn start_agent(
    state: State<'_, AppState>,
    id: String,
    working_dir: Option<String>,
    admin: Option<bool>,
) -> Result<LauncherConfig, String> {
    let agent = state.agent(&id)?;
    let dir = working_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        process::start_agent(&agent, dir, admin.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(dir) = working_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
    {
        return state
            .change(|cfg| {
                if let Some(a) = cfg.agents.iter_mut().find(|a| a.id == id) {
                    a.working_dir = Some(dir.to_owned());
                }
                cfg.recent_dirs.retain(|d| !d.eq_ignore_ascii_case(dir));
                cfg.recent_dirs.insert(0, dir.to_owned());
                cfg.recent_dirs.truncate(8);
            })
            .map_err(|e| format!("软件已启动，但未能保存工作目录：{e}"));
    }
    Ok(state.config.lock().unwrap().clone())
}

#[tauri::command]
async fn stop_idle_agents(
    app: AppHandle,
    revision: u64,
    requested: std::collections::HashMap<String, String>,
) -> Result<process::IdleStopResult, String> {
    let state = app.state::<AppState>();
    let _switch = state.proxy_switch.lock().await;
    let inner = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = inner.state::<AppState>();
        let mut monitor = state
            .status_monitor
            .monitor
            .lock()
            .map_err(|_| "读取运行状态失败")?;
        monitor.stop_idle(&state.config, revision, requested, |id, cfg| {
            proxy::ProxyLease::before_stop(id, &cfg.agents, &cfg.proxy_config)
                .map_or(true, |lease| lease.is_some())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn confirm_termination(app: &AppHandle, name: &str, action: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    app.dialog()
        .message(format!(
            "{name} 仍在运行，可能正在等待保存。强制结束会丢失未保存的内容。"
        ))
        .title(format!("确认{action}"))
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "强制结束".into(),
            "取消".into(),
        ))
        .blocking_show()
}

#[tauri::command]
async fn stop_agent(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    force: bool,
) -> Result<process::StopOutcome, String> {
    let _switch = state.proxy_switch.lock().await;
    let (agent, lease, associated) = {
        let cfg = state.config.lock().unwrap();
        let agent = cfg
            .agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| "未找到该 Agent".to_string())?;
        let associated =
            proxy::resolve_vpn_agent(&cfg.agents, &cfg.proxy_config).is_some_and(|a| a.id == id);
        (
            agent,
            proxy::ProxyLease::before_stop(&id, &cfg.agents, &cfg.proxy_config)?,
            associated,
        )
    };
    // Only the client associated with an active lease needs the switch lock through exit.
    let _guard = (associated || lease.is_some()).then_some(_switch);
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = process::stop_agent(&agent, force, || {
            confirm_termination(&app, &agent.name, "关闭")
        })?;
        if outcome != process::StopOutcome::Cancelled {
            if let Some(lease) = lease {
                lease.restore()?;
            }
        }
        Ok(outcome)
    })
    .await
    .map_err(|e| format!("任务执行失败: {}", e))?
}

#[tauri::command]
async fn restart_agent(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    working_dir: Option<String>,
) -> Result<process::StopOutcome, String> {
    let switch = state.proxy_switch.lock().await;
    let agent = state.agent(&id)?;
    let lease = proxy::ProxyLease::for_agent(&id)?;
    let associated = {
        let cfg = state.config.lock().unwrap();
        proxy::resolve_vpn_agent(&cfg.agents, &cfg.proxy_config).is_some_and(|vpn| vpn.id == id)
    };
    let _guard = (associated || lease.is_some()).then_some(switch);
    tauri::async_runtime::spawn_blocking(move || {
        let result = process::restart_agent(&agent, working_dir, || {
            confirm_termination(&app, &agent.name, "重启")
        });
        if let (Err(err), Some(lease)) = (&result, lease) {
            if !process::get_agent_statuses(std::slice::from_ref(&agent))
                .iter()
                .any(|s| s.running)
            {
                lease
                    .restore()
                    .map_err(|restore| format!("{err}；恢复系统代理失败：{restore}"))?;
            }
        }
        result
    })
    .await
    .map_err(|e| format!("任务执行失败: {}", e))?
}

#[tauri::command]
fn apply_folder_action_config(
    state: State<AppState>,
    action: folders::FolderAction,
) -> Result<LauncherConfig, String> {
    state.try_change(|cfg| folders::apply(cfg, action))
}

#[tauri::command]
fn apply_folder_action(
    state: State<AppState>,
    action: folders::FolderAction,
) -> Result<Vec<AgentFolder>, String> {
    apply_folder_action_config(state, action).map(|cfg| cfg.folders)
}

#[tauri::command]
fn save_folders(
    state: State<AppState>,
    folders: Vec<AgentFolder>,
) -> Result<LauncherConfig, String> {
    state.change(|cfg| {
        let valid_ids: std::collections::HashSet<&str> =
            cfg.agents.iter().map(|a| a.id.as_str()).collect();
        let mut seen_agents = std::collections::HashSet::new();
        let mut cleaned = Vec::new();
        for mut folder in folders {
            let name = folder.name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            folder.name = name;
            if folder.id.trim().is_empty() {
                folder.id = Uuid::new_v4().to_string();
            }
            folder
                .agent_ids
                .retain(|aid| valid_ids.contains(aid.as_str()) && seen_agents.insert(aid.clone()));
            cleaned.push(folder);
        }
        cfg.folders = cleaned;
    })
}

fn edited_proxy_config(
    mut next: ProxyConfig,
    previous: &ProxyConfig,
) -> Result<ProxyConfig, String> {
    let normalize = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    next.vpn_agent_id = normalize(next.vpn_agent_id);
    next.mihomo_api_url = normalize(next.mihomo_api_url);
    next.proxy_server_manual &= !next.proxy_server.trim().is_empty();
    next.proxy_server =
        normalize(Some(next.proxy_server)).unwrap_or_else(models::default_proxy_server);
    proxy::validate_settings(&next)?;
    next.mihomo_secret_dpapi = match next.mihomo_secret.take() {
        Some(raw) => normalize(Some(raw))
            .as_deref()
            .map(credentials::protect)
            .transpose()?,
        None if next.mihomo_api_url == previous.mihomo_api_url => {
            previous.mihomo_secret_dpapi.clone()
        }
        None => None,
    };
    next.has_mihomo_secret = next.mihomo_secret_dpapi.is_some();
    Ok(next)
}

#[tauri::command]
fn update_proxy_config(
    state: State<AppState>,
    proxy_config: ProxyConfig,
) -> Result<LauncherConfig, String> {
    state.try_change(|cfg| {
        cfg.proxy_config = edited_proxy_config(proxy_config, &cfg.proxy_config)?;
        Ok(())
    })
}

#[tauri::command]
async fn get_proxy_status(
    state: State<'_, AppState>,
    periodic: Option<bool>,
) -> Result<ProxyStatus, String> {
    let (agents, proxy_cfg) = {
        let cfg = state.config.lock().unwrap();
        (cfg.agents.clone(), cfg.proxy_config.clone())
    };
    let sampler = periodic.unwrap_or(false).then_some(&state.status_monitor);
    proxy::get_proxy_status(&agents, &proxy_cfg, sampler).await
}

#[tauri::command]
async fn set_system_proxy(
    state: State<'_, AppState>,
    enabled: bool,
    expected_enabled: Option<bool>,
) -> Result<ProxyStatus, String> {
    let _switch = state.proxy_switch.lock().await;
    if let Some(expected) = expected_enabled {
        if proxy::read_system_proxy()?.0 != expected {
            return Err("系统代理状态已改变，请重新确认".into());
        }
    }
    let (agents, proxy_cfg) = {
        let cfg = state.config.lock().unwrap();
        (cfg.agents.clone(), cfg.proxy_config.clone())
    };
    proxy::toggle_system_proxy(&agents, &proxy_cfg, enabled).await
}

#[tauri::command]
async fn set_proxy_mode(state: State<'_, AppState>, mode: String) -> Result<ProxyStatus, String> {
    let (agents, proxy_cfg) = {
        let cfg = state.config.lock().unwrap();
        (cfg.agents.clone(), cfg.proxy_config.clone())
    };
    proxy::set_mihomo_mode(&proxy_cfg, &mode).await?;
    proxy::get_proxy_status(&agents, &proxy_cfg, None).await
}

#[tauri::command]
async fn open_agent_folder(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let agent = state.agent(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let target = process::agent_location(&agent)?;
        process::open_in_explorer(&target)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_window_theme(window: tauri::WebviewWindow, theme: String) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use tauri::window::Color;
        use window_vibrancy::{clear_acrylic, clear_mica};

        // Ensure legacy DWM Acrylic/Mica backdrops stay disabled: on Windows 10,
        // SetWindowCompositionAttribute(ACCENT_ENABLE_ACRYLICBLURBEHIND) paints the
        // invisible 7px resize border and causes severe DWM drag/resize lag.
        let _ = clear_mica(&window);
        let _ = clear_acrylic(&window);

        match theme.as_str() {
            "light" => {
                let _ = window.set_theme(Some(tauri::Theme::Light));
                let _ = window.set_background_color(Some(Color(244, 247, 252, 255)));
            }
            _ => {
                let _ = window.set_theme(Some(tauri::Theme::Dark));
                let _ = window.set_background_color(Some(Color(16, 22, 38, 255)));
            }
        }
        Ok(false)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, theme);
        Ok(false)
    }
}

fn initial_state(updating: bool) -> AppState {
    let loaded = storage::load_config_with_status(updating);
    let mut initial_config = loaded.config;

    let mut warning = loaded.warning;
    let mut needs_save = loaded.deferred_save;
    for agent in &mut initial_config.agents {
        let original = agent.clone();
        registry::repair_identity(agent);
        needs_save |= *agent != original;
    }
    if !loaded.backup_failed && (loaded.first_run || initial_config.scan_pending) {
        initial_config.scan_pending = false;
        needs_save = true;
        warning.get_or_insert_with(|| "点击「扫描」可发现并导入本机 Agent".into());
    }
    if needs_save && !loaded.backup_failed && !updating {
        if let Err(e) = storage::save_config(&initial_config) {
            warning = Some(e);
        }
    }

    AppState {
        config: Mutex::new(initial_config),
        config_warning: warning,
        backup_failed: loaded.backup_failed,
        save_after_handoff: updating && needs_save && !loaded.backup_failed,
        window_actions: Mutex::new(()),
        status_monitor: status::StatusSampler::default(),
        proxy_switch: tokio::sync::Mutex::new(()),
    }
}

#[tauri::command]
fn confirm_launcher_ready(
    handoff: State<Mutex<Option<replacement::Handoff>>>,
    state: State<AppState>,
) -> Result<(), String> {
    let mut pending = handoff.lock().unwrap();
    if let Some(h) = pending.as_ref() {
        h.confirm().map_err(|e| e.to_string())?;
        *pending = None;
        if state.save_after_handoff {
            state.save(&state.config.lock().unwrap())?;
        }
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Some(code) = cli::run_session() {
        std::process::exit(code);
    }
    if let Some(result) = replacement::run_watcher() {
        if let Err(e) = result {
            eprintln!("更新恢复失败：{e}");
        }
        return;
    }
    let handoff = match replacement::wait_for_previous() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("更新交接失败：{e}");
            return;
        }
    };
    let silent_start = std::env::args_os()
        .skip(1)
        .any(|arg| arg == SILENT_START_ARG);
    let updating = handoff.is_some();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().skip(1).any(|arg| arg == SILENT_START_ARG) {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![SILENT_START_ARG]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Mutex::new(handoff))
        .manage(updater::UpdaterState::default())
        .manage(icons::IconCache::default())
        .setup(move |app| {
            let state = initial_state(updating);
            let relay_settings = state.config.lock().unwrap().audio_relay;
            app.manage(state);
            audio_relay::start(app.handle(), relay_settings);
            let mut logger = tauri_plugin_log::Builder::default().level(log::LevelFilter::Info);
            if !cfg!(debug_assertions) {
                logger = logger.targets([tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::LogDir { file_name: None },
                )
                .filter(|m| m.target() == module_path!())]);
            }
            // A read-only log directory must not prevent launching or repairing autostart.
            let _ = app.handle().plugin(logger.build());

            let repair = autostart::Registration::read(app.handle()).and_then(|reg| {
                if reg.enabled && !reg.current() {
                    reg.apply_autostart(true, || Ok(()))?;
                    log::info!("已修复开机启动路径与静默启动参数");
                }
                Ok(())
            });
            if let Err(e) = repair {
                log::warn!("未能核对或修复开机启动：{e}");
            }

            if let Err(e) = apply_shortcuts(
                app.handle(),
                &app.state::<AppState>().config.lock().unwrap(),
            ) {
                log::warn!("Initial global shortcut registration failed: {}", e);
            }

            let show_item =
                MenuItem::with_id(app, "show", "打开 Agent 启动器", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip(format!("Agent Launcher v{}", app.package_info().version))
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        show_main_window(app);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // The window starts hidden so an automatic launch never flashes on screen.
            if !silent_start {
                show_main_window(app.handle());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Resized(_) = event {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.emit("workspace-hidden", ());
                } else if window.is_visible().unwrap_or(false) {
                    let _ = window.emit("workspace-shown", ());
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                let _ = window.emit("workspace-hidden", ());
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            audio_relay::audio_relay_status,
            updater::get_app_version,
            updater::check_for_update,
            updater::install_update,
            set_skipped_version,
            get_config,
            get_config_warning,
            confirm_launcher_ready,
            get_agent_icons,
            get_statuses,
            set_agent_window,
            hide_all_windows,
            shortcut_warning,
            scan_system,
            scan_system_report,
            workspace::removal::prepare_removal,
            workspace::removal::run_removal,
            workspace::removal::review_removal,
            workspace::removal::system_uninstall,
            workspace::open_software,
            workspace::open_software_folder,
            workspace::software_icon,
            workspace::add_software,
            workspace::preferences,
            workspace::save_preferences,
            workspace::workspace_active,
            get_software_catalog,
            confirm_agent_path,
            import_candidates,
            upsert_agent,
            delete_agent,
            toggle_pin,
            toggle_stop_whitelist,
            update_scan_dirs,
            get_autostart_enabled,
            update_settings,
            set_shortcut_suspended,
            get_config_file_path,
            start_agent,
            stop_agent,
            stop_idle_agents,
            restart_agent,
            open_agent_folder,
            save_folders,
            apply_folder_action,
            apply_folder_action_config,
            update_proxy_config,
            get_proxy_status,
            set_system_proxy,
            set_proxy_mode,
            set_window_theme
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
