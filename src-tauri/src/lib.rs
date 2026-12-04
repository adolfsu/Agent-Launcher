mod models;
mod process;
mod registry;
mod scanner;
mod storage;

use models::{AgentEntry, AgentStatus, LauncherConfig, ScanCandidate};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, State, WindowEvent,
};
use uuid::Uuid;

struct AppState {
    config: Mutex<LauncherConfig>,
}

#[tauri::command]
fn get_config(state: State<AppState>) -> LauncherConfig {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
fn get_statuses(state: State<AppState>) -> Vec<AgentStatus> {
    let cfg = state.config.lock().unwrap().clone();
    process::get_agent_statuses(&cfg.agents)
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
            a.executable_path.eq_ignore_ascii_case(&cand.executable_path)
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
fn update_scan_dirs(state: State<AppState>, scan_dirs: Vec<String>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().unwrap();
    cfg.scan_dirs = scan_dirs;
    storage::save_config(&cfg)?;
    Ok(cfg.clone())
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
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            config: Mutex::new(initial_config),
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            let show_item = MenuItem::with_id(app, "show", "打开 Agent 启动器", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip("Agent Launcher")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.unminimize();
                            let _ = window.set_focus();
                        }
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
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.show();
                                let _ = window.unminimize();
                                let _ = window.set_focus();
                            }
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_statuses,
            scan_system,
            import_candidates,
            upsert_agent,
            delete_agent,
            toggle_pin,
            update_scan_dirs,
            start_agent,
            stop_agent,
            restart_agent,
            open_agent_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
