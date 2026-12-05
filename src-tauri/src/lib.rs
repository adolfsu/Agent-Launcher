mod icons;
mod models;
mod process;
mod registry;
mod replacement;
mod scanner;
mod storage;
mod updater;
mod windows;

use models::{AgentEntry, AgentStatus, LauncherConfig, ScanCandidate};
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
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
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
        } else {
            let _ = window.show();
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
                    let agents = app
                        .state::<AppState>()
                        .config
                        .lock()
                        .unwrap()
                        .agents
                        .clone();
                    if let Err(err) = windows::hide_all(&agents) {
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
fn get_statuses(state: State<AppState>) -> Vec<AgentStatus> {
    let cfg = state.config.lock().unwrap().clone();
    let mut statuses = process::get_agent_statuses(&cfg.agents);
    windows::fill_states(&cfg.agents, &mut statuses);
    statuses
}

#[tauri::command]
async fn set_agent_window(
    state: State<'_, AppState>,
    id: String,
    show: bool,
) -> Result<usize, String> {
    let agent = state
        .config
        .lock()
        .unwrap()
        .agents
        .iter()
        .find(|a| a.id == id)
        .cloned()
        .ok_or_else(|| "未找到该软件".to_string())?;
    tauri::async_runtime::spawn_blocking(move || windows::set_agent_window(&agent, show))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn hide_all_windows(state: State<'_, AppState>) -> Result<usize, String> {
    let agents = state.config.lock().unwrap().agents.clone();
    tauri::async_runtime::spawn_blocking(move || windows::hide_all(&agents))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn scan_system(state: State<AppState>) -> Vec<ScanCandidate> {
    let cfg = state.config.lock().unwrap().clone();
    scanner::scan_agents(&cfg.scan_dirs, &cfg.agents)
}

#[tauri::command]
fn import_candidates(
    state: State<AppState>,
    candidates: Vec<ScanCandidate>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    for cand in candidates {
        let exists = cfg.agents.iter().any(|a| {
            a.executable_path
                .eq_ignore_ascii_case(&cand.executable_path)
                || (a.signature_id.is_some() && a.signature_id == cand.signature_id)
        });
        if !exists {
            cfg.agents.push(AgentEntry {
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
            });
        }
    }
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn upsert_agent(state: State<AppState>, mut agent: AgentEntry) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    if agent.id.trim().is_empty() {
        agent.id = Uuid::new_v4().to_string();
    }
    if let Some(existing) = cfg.agents.iter_mut().find(|a| a.id == agent.id) {
        *existing = agent;
    } else {
        cfg.agents.push(agent);
    }
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn delete_agent(state: State<AppState>, id: String) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    cfg.agents.retain(|a| a.id != id);
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn toggle_pin(state: State<AppState>, id: String) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    if let Some(agent) = cfg.agents.iter_mut().find(|a| a.id == id) {
        agent.pinned = !agent.pinned;
    }
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn update_scan_dirs(
    state: State<AppState>,
    scan_dirs: Vec<String>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    cfg.scan_dirs = scan_dirs;
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn get_autostart_enabled(app: AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|e| format!("读取开机启动状态失败: {}", e))
}

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|e| format!("更新开机启动设置失败: {}", e))
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<AppState>,
    shortcut: Option<String>,
    hide_shortcut: Option<String>,
    autostart: bool,
    auto_check_update: Option<bool>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    let normalize = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let mut next = cfg.clone();
    if let Some(auto) = auto_check_update {
        next.auto_check_update = auto;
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
    let previous_autostart = get_autostart_enabled(app.clone())?;

    if let Err(err) = apply_shortcuts(&app, &next) {
        let _ = apply_shortcuts(&app, &cfg);
        return Err(err);
    }

    // Persist only after both system settings succeed, and restore them on failure.
    let result = if previous_autostart != autostart {
        apply_autostart(&app, autostart)
    } else {
        Ok(())
    }
    .and_then(|_| storage::save_config(&next));
    if let Err(mut err) = result {
        if previous_autostart != autostart {
            if let Err(restore_err) = apply_autostart(&app, previous_autostart) {
                err.push_str(&format!("；恢复开机启动设置失败: {}", restore_err));
            }
        }
        if let Err(restore_err) = apply_shortcuts(&app, &cfg) {
            err.push_str(&format!("；恢复快捷键失败: {}", restore_err));
        }
        return Err(err);
    }
    *cfg = next;
    Ok(cfg.clone())
}

#[tauri::command]
fn set_skipped_version(
    state: State<AppState>,
    version: Option<String>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    let mut next = cfg.clone();
    next.skipped_version = version
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    storage::save_config(&next)?;
    *cfg = next;
    Ok(cfg.clone())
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
    for value in [&cfg.toggle_shortcut, &cfg.hide_shortcut]
        .into_iter()
        .flatten()
    {
        if !app.global_shortcut().is_registered(value.as_str())
            || !value
                .parse::<Shortcut>()
                .is_ok_and(|key| keys.insert(key.id()))
        {
            return Some(format!("快捷键「{value}」未生效，请更换组合后保存"));
        }
    }
    None
}

#[tauri::command]
fn get_config_file_path() -> String {
    storage::config_path().to_string_lossy().to_string()
}

#[tauri::command]
fn start_agent(
    state: State<AppState>,
    id: String,
    working_dir: Option<String>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    let agent = cfg
        .agents
        .iter()
        .find(|a| a.id == id)
        .cloned()
        .ok_or_else(|| "未找到该 Agent".to_string())?;

    if let Some(ref dir) = working_dir {
        if !dir.trim().is_empty() {
            cfg.recent_dirs.retain(|d| !d.eq_ignore_ascii_case(dir));
            cfg.recent_dirs.insert(0, dir.clone());
            cfg.recent_dirs.truncate(8);
            if let Some(a) = cfg.agents.iter_mut().find(|a| a.id == id) {
                a.working_dir = Some(dir.clone());
            }
            let _ = storage::save_config(&cfg);
        }
    }

    process::start_agent(&agent, working_dir)?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn stop_agent(state: State<'_, AppState>, id: String, force: bool) -> Result<(), String> {
    let agent = {
        let cfg = state.config.lock().unwrap();
        cfg.agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| "未找到该 Agent".to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || process::stop_agent(&agent, force))
        .await
        .map_err(|e| format!("任务执行失败: {}", e))?
}

#[tauri::command]
async fn restart_agent(
    state: State<'_, AppState>,
    id: String,
    working_dir: Option<String>,
) -> Result<(), String> {
    let agent = {
        let cfg = state.config.lock().unwrap();
        cfg.agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| "未找到该 Agent".to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || process::restart_agent(&agent, working_dir))
        .await
        .map_err(|e| format!("任务执行失败: {}", e))?
}

#[tauri::command]
fn open_agent_folder(state: State<AppState>, id: String) -> Result<(), String> {
    let agent = {
        let cfg = state.config.lock().unwrap();
        cfg.agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| "未找到该 Agent".to_string())?
    };
    process::open_in_explorer(&agent.executable_path)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if replacement::wait_for_previous().is_err() {
        return;
    }
    let silent_start = std::env::args_os()
        .skip(1)
        .any(|arg| arg == SILENT_START_ARG);
    let first_run = !storage::config_exists();
    let mut initial_config = storage::load_config();

    if first_run {
        let discovered = scanner::scan_agents(&initial_config.scan_dirs, &initial_config.agents);
        for cand in discovered {
            initial_config.agents.push(AgentEntry {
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
            });
        }
        let _ = storage::save_config(&initial_config);
    }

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
        .manage(updater::UpdaterState::default())
        .manage(icons::IconCache::default())
        .manage(AppState {
            config: Mutex::new(initial_config),
        })
        .setup(move |app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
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

            let _tray = TrayIconBuilder::new()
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
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            updater::get_app_version,
            updater::check_for_update,
            updater::install_update,
            set_skipped_version,
            get_config,
            get_agent_icons,
            get_statuses,
            set_agent_window,
            hide_all_windows,
            shortcut_warning,
            scan_system,
            import_candidates,
            upsert_agent,
            delete_agent,
            toggle_pin,
            update_scan_dirs,
            get_autostart_enabled,
            update_settings,
            set_shortcut_suspended,
            get_config_file_path,
            start_agent,
            stop_agent,
            restart_agent,
            open_agent_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
