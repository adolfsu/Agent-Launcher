mod native;
mod session;

use serde::{Deserialize, Serialize};
use session::{Notice, Reader, Status};
use std::{path::PathBuf, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Settings {
    pub enabled: bool,
    pub warn_before_limit: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            warn_before_limit: true,
        }
    }
}

pub(crate) struct Monitor {
    settings: watch::Sender<Settings>,
    status: Mutex<Status>,
}

impl Monitor {
    pub fn configure(&self, settings: Settings) {
        self.settings.send_replace(settings);
        if !settings.enabled {
            *self.status.lock().unwrap() = Status::Unknown;
        }
    }
}

#[tauri::command]
pub(crate) fn audio_relay_status(monitor: State<'_, Monitor>) -> &'static str {
    match *monitor.status.lock().unwrap() {
        Status::Unknown => "未知",
        Status::Connecting => "连接中",
        Status::Connected => "已连接",
        Status::Retrying => "重试中",
        Status::Disconnected => "已断开",
    }
}

fn notify(app: &AppHandle, notice: Notice) {
    let message = match notice {
        Notice::FiveMinutesLeft => "AudioRelay 已连接 55 分钟，手机麦克风可能在满一小时时断开。",
        Notice::Limit => "AudioRelay 连接满约一小时后断开，请在电脑端重新选择手机。",
        Notice::Lost => "AudioRelay 麦克风已断开，请在电脑端重新选择手机。",
    };
    let _ = app.emit("audio-relay-notice", message);
    if let Some(window) = app.get_webview_window("main") {
        if !window.is_focused().unwrap_or(false) {
            if let Ok(hwnd) = window.hwnd() {
                native::balloon(hwnd.0, message);
            }
        }
    }
}

pub(crate) fn start(app: &AppHandle, initial: Settings) {
    let (settings, mut rx) = watch::channel(initial);
    app.manage(Monitor {
        settings,
        status: Mutex::default(),
    });
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = PathBuf::from(base).join("AudioRelay/Logs/audiorelay.log");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut reader = Reader::default();
        loop {
            let config = *rx.borrow_and_update();
            if !config.enabled {
                reader = Reader::default();
                if rx.changed().await.is_err() {
                    break;
                }
                continue;
            }
            let log = path.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                let sample = reader.poll(
                    &log,
                    native::connected,
                    session::now(),
                    config.warn_before_limit,
                );
                (reader, sample)
            })
            .await;
            let (next, (status, notice)) = result.unwrap_or_default();
            reader = next;
            let monitor = app.state::<Monitor>();
            if !rx.has_changed().unwrap_or(true) {
                *monitor.status.lock().unwrap() = status;
                if let Some(notice) = notice {
                    notify(&app, notice);
                }
            }
            if matches!(
                tokio::time::timeout(Duration::from_secs(3), rx.changed()).await,
                Ok(Err(_))
            ) {
                break;
            }
        }
    });
}
