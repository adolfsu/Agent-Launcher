use crate::models::{AgentEntry, AgentStatus, LaunchMode, WindowState};
use crate::process;
use std::{sync::Mutex, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::*,
};

static WINDOW_ACTION: Mutex<()> = Mutex::new(());

fn terminal_marker(id: &str) -> String {
    format!("[Agent Launcher/{id}]")
}

pub fn terminal_title(agent: &AgentEntry) -> String {
    format!("{} {}", agent.name, terminal_marker(&agent.id))
}

struct AppWindow {
    handle: HWND,
    pid: u32,
    visible: bool,
    regular: bool,
    classic_console: bool,
    terminal_title: Option<String>,
}

fn owner_pid(handle: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(handle, &mut pid) };
    pid
}

unsafe extern "system" fn collect(handle: HWND, data: LPARAM) -> i32 {
    let pid = owner_pid(handle);
    if pid == 0 || pid == std::process::id() || handle == GetShellWindow() {
        return 1;
    }
    let style = GetWindowLongW(handle, GWL_STYLE) as u32;
    let extended = GetWindowLongW(handle, GWL_EXSTYLE) as u32;
    let visible = IsWindowVisible(handle) != 0;
    let titled = GetWindowTextLengthW(handle) > 0;
    let framed = style & WS_CAPTION != 0 || extended & WS_EX_APPWINDOW != 0;
    // An unmarked, naturally hidden tray window must look like an actual main window.
    let regular = style & WS_CHILD == 0
        && extended & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
        && if visible {
            titled || framed
        } else {
            titled && framed && GetWindow(handle, GW_OWNER).is_null()
        };
    let mut class = [0u16; 64];
    let len = GetClassNameW(handle, class.as_mut_ptr(), class.len() as i32);
    let class = String::from_utf16_lossy(&class[..len as usize]);
    let terminal_title = match class.as_str() {
        "CASCADIA_HOSTING_WINDOW_CLASS" | "ConsoleWindowClass" => {
            let mut title = [0u16; 512];
            let len = GetWindowTextW(handle, title.as_mut_ptr(), title.len() as i32);
            Some(String::from_utf16_lossy(&title[..len as usize]))
        }
        _ => None,
    };
    // EnumWindows invokes callbacks synchronously on this thread.
    (*(data as *mut Vec<AppWindow>)).push(AppWindow {
        handle,
        pid,
        visible,
        regular,
        terminal_title,
        classic_console: class == "ConsoleWindowClass",
    });
    1
}

fn enumerate() -> Result<Vec<AppWindow>, String> {
    let mut windows = Vec::new();
    let ok = unsafe { EnumWindows(Some(collect), &mut windows as *mut _ as LPARAM) };
    if ok == 0 {
        return Err(format!(
            "读取窗口列表失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(windows)
}

pub(crate) fn request_close(pids: &std::collections::HashSet<u32>) -> Result<(), String> {
    for w in enumerate()? {
        if w.regular && pids.contains(&w.pid) && owner_pid(w.handle) == w.pid {
            unsafe {
                PostMessageW(w.handle, WM_CLOSE, 0, 0);
            }
        }
    }
    Ok(())
}

fn belongs(window: &AppWindow, status: &AgentStatus, terminal: Option<&str>) -> bool {
    match &window.terminal_title {
        // A Windows Terminal process can own other windows and unrelated tabs.
        // Only match a dedicated terminal carrying this entry's full title.
        Some(title) => {
            terminal.is_some_and(|marker| title.contains(marker))
                || (window.classic_console
                    && (status.console_owners.contains(&window.pid)
                        || status.pids.contains(&window.pid)))
        }
        None => status.pids.contains(&window.pid),
    }
}

struct ManagedWindow {
    window: AppWindow,
    agent_index: usize,
    property: Vec<u16>,
    marked: bool,
}

fn hidden_property(id: &str) -> Vec<u16> {
    format!("com.local.agent-launcher.hidden/{id}")
        .encode_utf16()
        .chain([0])
        .collect()
}

fn managed_windows(
    agents: &[AgentEntry],
    statuses: &[AgentStatus],
) -> Result<Vec<ManagedWindow>, String> {
    let identities: Vec<_> = agents
        .iter()
        .map(|agent| {
            let terminal =
                (agent.launch_mode == LaunchMode::CliTerminal).then(|| terminal_marker(&agent.id));
            (terminal, hidden_property(&agent.id))
        })
        .collect();
    let mut result = Vec::new();
    for window in enumerate()? {
        for (index, (terminal, property)) in identities.iter().enumerate() {
            // This property lives on the HWND itself. It survives a launcher restart
            // or the CLI child exiting inside a hidden console, but never HWND reuse.
            let marked = unsafe { !GetPropW(window.handle, property.as_ptr()).is_null() };
            if marked || (window.regular && belongs(&window, &statuses[index], terminal.as_deref()))
            {
                result.push(ManagedWindow {
                    window,
                    agent_index: index,
                    property: property.clone(),
                    marked,
                });
                break;
            }
        }
    }
    Ok(result)
}

pub fn fill_states(agents: &[AgentEntry], statuses: &mut [AgentStatus]) {
    let Ok(windows) = managed_windows(agents, statuses) else {
        return;
    };
    for target in windows {
        let state = &mut statuses[target.agent_index].window_state;
        if target.window.visible {
            *state = WindowState::Visible;
        } else if *state == WindowState::None {
            *state = WindowState::Hidden;
        }
    }
}

fn change_visibility(target: &ManagedWindow, show: bool) -> bool {
    let window = &target.window;
    unsafe {
        if owner_pid(window.handle) != window.pid {
            return false;
        }
        if show {
            return request_show(window);
        }
        if SetPropW(window.handle, target.property.as_ptr(), 1usize as _) == 0 {
            return false;
        }
        if ShowWindowAsync(window.handle, SW_HIDE) == 0 {
            RemovePropW(window.handle, target.property.as_ptr());
            return false;
        }
        true
    }
}

fn request_show(window: &AppWindow) -> bool {
    let cmd = if unsafe { IsIconic(window.handle) } != 0 {
        SW_RESTORE
    } else {
        SW_SHOWNA
    };
    unsafe { ShowWindowAsync(window.handle, cmd) != 0 }
}

fn settled(window: &AppWindow, show: bool) -> bool {
    owner_pid(window.handle) == window.pid
        && unsafe {
            (IsWindowVisible(window.handle) != 0) == show && (!show || IsIconic(window.handle) == 0)
        }
}

pub fn restore_hidden_windows(agent: &AgentEntry) -> Result<usize, String> {
    let _guard = WINDOW_ACTION.lock().unwrap();
    let property = hidden_property(&agent.id);
    restore_marked(&property, enumerate()?)
}

fn restore_marked(property: &[u16], windows: Vec<AppWindow>) -> Result<usize, String> {
    let marked = |w: &AppWindow| {
        owner_pid(w.handle) == w.pid && unsafe { !GetPropW(w.handle, property.as_ptr()).is_null() }
    };
    let targets: Vec<_> = windows.into_iter().filter(&marked).collect();
    if targets.is_empty() {
        return Ok(0);
    }
    for w in &targets {
        if marked(w) {
            request_show(w);
        }
    }
    for _ in 0..25 {
        if targets.iter().all(|w| !marked(w) || settled(w, true)) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let mut restored = 0;
    let mut failed = false;
    for w in &targets {
        if !marked(w) {
            continue;
        } // The foreign window may have closed.
        if settled(w, true) {
            unsafe {
                RemovePropW(w.handle, property.as_ptr());
            }
            restored += 1;
        }
        failed |= marked(w);
    }
    if failed {
        Err("该条目仍有隐藏窗口未能恢复显示，已取消移除以避免窗口滞留后台".into())
    } else {
        Ok(restored)
    }
}

fn apply(agents: &[AgentEntry], show: bool, bulk: bool) -> Result<usize, String> {
    let _guard = WINDOW_ACTION.lock().unwrap();
    let statuses = process::get_agent_statuses(agents);
    let mut targets = managed_windows(agents, &statuses)?;
    if targets.is_empty() && !bulk {
        return Err("当前没有可操作的独立窗口".into());
    }

    if show {
        if targets.iter().any(|w| w.marked) {
            targets.retain(|w| w.marked);
        } else {
            // Z order comes from EnumWindows. Prefer the active dialog or topmost
            // visible main window. A tray app can instead have a hidden main window.
            if targets.iter().any(|t| t.window.visible) {
                targets.retain(|t| t.window.visible);
            }
            targets.truncate(1);
        }
    } else {
        targets.retain(|t| t.window.visible);
    }
    if targets.is_empty() {
        return Ok(0);
    }
    let requested: Vec<_> = targets
        .iter()
        .filter(|w| change_visibility(w, show))
        .collect();
    // Foreign UI threads process ShowWindowAsync in their own message loop.
    for _ in 0..25 {
        if requested.iter().all(|t| settled(&t.window, show)) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let changed: Vec<_> = requested
        .into_iter()
        .filter(|t| settled(&t.window, show))
        .collect();
    if show {
        for t in &changed {
            unsafe { RemovePropW(t.window.handle, t.property.as_ptr()) };
        }
        if let Some(t) = changed.first() {
            if unsafe {
                SetForegroundWindow(t.window.handle) == 0
                    && GetForegroundWindow() != t.window.handle
            } {
                return Err("窗口已显示，Windows 暂未允许切换到前台".into());
            }
        }
    }
    if changed.len() != targets.len() {
        return Err(format!(
            "已{} {} 个窗口，另有 {} 个窗口未响应或无权操作",
            if show { "显示" } else { "隐藏" },
            changed.len(),
            targets.len() - changed.len()
        ));
    }
    Ok(changed.len())
}

pub fn hide_all(agents: &[AgentEntry]) -> Result<usize, String> {
    apply(agents, false, true)
}

pub fn set_agent_window(agent: &AgentEntry, show: bool) -> Result<usize, String> {
    apply(std::slice::from_ref(agent), show, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ptr, sync::mpsc};

    // A zero-sized offscreen window exercises User32 without showing test UI.
    struct Fixture(HWND);
    impl Fixture {
        fn new() -> Self {
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    windows_sys::w!("STATIC"),
                    ptr::null(),
                    WS_POPUP,
                    -32000,
                    -32000,
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            Self(hwnd)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    fn window(hwnd: HWND) -> AppWindow {
        AppWindow {
            handle: hwnd,
            pid: owner_pid(hwnd),
            visible: false,
            regular: false,
            classic_console: false,
            terminal_title: None,
        }
    }

    #[test]
    fn restore_shows_only_marked_windows_and_clears_their_property() {
        let (send, recv) = mpsc::channel();
        let (release, wait) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let (marked, other) = (Fixture::new(), Fixture::new());
            send.send((marked.0 as usize, other.0 as usize)).unwrap();
            let mut message = MSG::default();
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                wait.recv_timeout(Duration::from_millis(2))
            {
                unsafe {
                    while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&message);
                    }
                }
            }
        });
        let (marked, other) = recv.recv_timeout(Duration::from_secs(5)).unwrap();
        let (marked, other) = (marked as HWND, other as HWND);
        let property = hidden_property("test-restore");
        let other_property = hidden_property("test-other");
        for (w, key) in [(marked, &property), (other, &other_property)] {
            assert_ne!(unsafe { SetPropW(w, key.as_ptr(), 1usize as _) }, 0);
        }
        assert_eq!(
            restore_marked(&property, vec![window(marked), window(other)]).unwrap(),
            1
        );
        unsafe {
            assert_ne!(IsWindowVisible(marked), 0);
            assert_eq!(IsWindowVisible(other), 0);
            assert!(GetPropW(marked, property.as_ptr()).is_null());
            assert!(!RemovePropW(other, other_property.as_ptr()).is_null());
        }
        assert_eq!(restore_marked(&property, vec![window(marked)]).unwrap(), 0);
        drop(release);
        worker.join().unwrap();
    }

    #[test]
    fn unresponsive_hidden_window_keeps_marker_and_rejects_removal() {
        let property = hidden_property("test-no-pump");
        let (send, recv) = mpsc::channel();
        let (release, wait) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let w = Fixture::new();
            send.send(w.0 as usize).unwrap();
            let _ = wait.recv_timeout(Duration::from_secs(5)); // deliberately no message pump
        });
        let hwnd = recv.recv_timeout(Duration::from_secs(5)).unwrap() as HWND;
        assert_ne!(unsafe { SetPropW(hwnd, property.as_ptr(), 1usize as _) }, 0);
        let result = restore_marked(&property, vec![window(hwnd)]);
        assert!(result.unwrap_err().contains("已取消移除"));
        assert!(!unsafe { RemovePropW(hwnd, property.as_ptr()) }.is_null());
        drop(release);
        worker.join().unwrap();
    }
}
