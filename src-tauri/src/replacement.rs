use std::{
    ffi::OsStr,
    fs, io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Command,
    ptr,
    sync::{Arc, Mutex},
};
use tempfile::NamedTempFile;
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::ReplaceFileW,
    System::Threading::{
        CreateEventW, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects,
        WaitForSingleObject, EVENT_MODIFY_STATE, PROCESS_SYNCHRONIZE,
    },
};

const WATCH_UPDATE: &str = "--watch-portable-update";
const AFTER_UPDATE: &str = "--after-portable-update";
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
fn owned(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(h) })
    }
}
fn backup(exe: &Path, id: Uuid) -> PathBuf {
    exe.with_file_name(format!("AgentLauncher-previous-{id}.exe"))
}

// Windows may still hold the image briefly after creation failed or the
// process exited. Retry only transient file access and sharing errors.
fn retry_image_access(mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        match action() {
            Err(e)
                if matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}
fn event_name(id: Uuid) -> Vec<u16> {
    wide(OsStr::new(&format!(r"Local\AgentLauncher.Update.{id}")))
}

fn replace(target: &Path, new: &Path, previous: Option<&Path>) -> io::Result<()> {
    let prev = previous.map(|p| wide(p.as_os_str()));
    if unsafe {
        ReplaceFileW(
            wide(target.as_os_str()).as_ptr(),
            wide(new.as_os_str()).as_ptr(),
            prev.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn replace_and_start(exe: &Path, file: NamedTempFile, silent: bool) -> io::Result<()> {
    let id = Uuid::new_v4();
    let old = backup(exe, id);
    let ready = owned(unsafe { CreateEventW(ptr::null(), 1, 0, event_name(id).as_ptr()) })?;
    // Closing the writer allows Windows to map the replacement as an executable.
    let staged = file.into_temp_path();
    if let Err(e) = replace(exe, &staged, Some(&old)) {
        if !exe.exists() && old.is_file() {
            retry_image_access(|| fs::rename(&old, exe))?;
        }
        return Err(e);
    }
    let start = || -> io::Result<()> {
        let mut cmd = Command::new(exe);
        cmd.arg(AFTER_UPDATE)
            .arg(std::process::id().to_string())
            .arg(id.to_string());
        if silent {
            cmd.arg("--silent");
        }
        let mut child = cmd.spawn()?;
        let handles = [ready.as_raw_handle(), child.as_raw_handle()];
        if unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 15_000) } != WAIT_OBJECT_0 {
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
            return Err(io::Error::other("新版未能启动"));
        }
        Ok(())
    };
    if let Err(e) = start() {
        // ReplaceFileW opens its replacement for writing, which Windows refuses
        // for the still-running old image. Renaming that image needs no write handle.
        retry_image_access(|| fs::rename(&old, exe)).map_err(|rollback| {
            io::Error::other(format!(
                "{e}；恢复失败：{rollback}，旧版保存在 {}",
                old.display()
            ))
        })?;
        return Err(e);
    }
    Ok(())
}

// Called before Tauri's single-instance plugin so the new process never wakes or
// forwards its launch arguments to the still-exiting old instance.
pub struct Handoff {
    initialized: Arc<Mutex<OwnedHandle>>,
}
impl Handoff {
    pub fn confirm(&self) -> io::Result<()> {
        let event = self
            .initialized
            .lock()
            .map_err(|_| io::Error::other("无法确认更新"))?;
        if unsafe { SetEvent(event.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn phase(id: Uuid, stage: &str) -> Vec<u16> {
    wide(OsStr::new(&format!(
        r"Local\AgentLauncher.Update.{id}.{stage}"
    )))
}
fn create_event(name: &[u16]) -> io::Result<OwnedHandle> {
    owned(unsafe { CreateEventW(ptr::null(), 1, 0, name.as_ptr()) })
}

fn process_args(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> io::Result<(OwnedHandle, Uuid, bool)> {
    let pid = args
        .next()
        .and_then(|v| v.to_str()?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let id = args
        .next()
        .and_then(|v| v.to_str()?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    Ok((
        owned(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) })?,
        id,
        args.any(|s| s == "--silent"),
    ))
}

const READY_TIMEOUT_MS: u32 = 120_000;

pub fn wait_for_previous() -> io::Result<Option<Handoff>> {
    wait_for_previous_with_timeout(READY_TIMEOUT_MS)
}

pub(crate) fn wait_for_previous_with_timeout(timeout_ms: u32) -> io::Result<Option<Handoff>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(AFTER_UPDATE)) {
        return Ok(None);
    }
    let (parent, id, silent) = process_args(args)?;
    let ready = owned(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event_name(id).as_ptr()) })?;
    if unsafe { SetEvent(ready.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { WaitForSingleObject(parent.as_raw_handle(), 60_000) } != WAIT_OBJECT_0 {
        return Err(io::Error::other("旧版没有按时退出"));
    }
    let exe = std::env::current_exe()?;
    let old = backup(&exe, id);
    if !old.exists() {
        // 0.4.0 originally staged a non-executable backup name.
        fs::rename(
            exe.with_file_name(format!(".agent-launcher-previous-{id}.tmp")),
            &old,
        )?;
    }
    let initialized = create_event(&phase(id, "initialized"))?;
    let armed = create_event(&phase(id, "watching"))?;
    let mut cmd = Command::new(&exe);
    cmd.arg(WATCH_UPDATE)
        .arg(std::process::id().to_string())
        .arg(id.to_string());
    if silent {
        cmd.arg("--silent");
    }
    let watcher = cmd.spawn()?;
    let handles = [armed.as_raw_handle(), watcher.as_raw_handle()];
    if unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 15_000) } != WAIT_OBJECT_0 {
        return Err(io::Error::other(format!(
            "未能监控更新，旧版保存在 {}",
            old.display()
        )));
    }
    // Only the unconfirmed replacement can time itself out. The watcher then
    // follows the same rollback path as on an initialization crash.
    let timer = initialized.try_clone()?;
    let initialized = Arc::new(Mutex::new(initialized));
    let guard = initialized.clone();
    std::thread::Builder::new()
        .name("update-readiness".into())
        .spawn(move || {
            if unsafe { WaitForSingleObject(timer.as_raw_handle(), timeout_ms) } == WAIT_TIMEOUT {
                // Serialize the final check with confirm() at the deadline.
                let _lock = guard.lock().unwrap_or_else(|e| e.into_inner());
                if unsafe { WaitForSingleObject(timer.as_raw_handle(), 0) } == WAIT_TIMEOUT {
                    std::process::exit(1);
                }
            }
        })?;
    Ok(Some(Handoff { initialized }))
}

pub fn run_watcher() -> Option<io::Result<()>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(WATCH_UPDATE)) {
        return None;
    }
    Some((|| {
        let (child, id, silent) = process_args(args)?;
        let exe = std::env::current_exe()?;
        let old = backup(&exe, id);
        let initialized = owned(unsafe {
            OpenEventW(PROCESS_SYNCHRONIZE, 0, phase(id, "initialized").as_ptr())
        })?;
        let armed =
            owned(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, phase(id, "watching").as_ptr()) })?;
        if unsafe { SetEvent(armed.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let handles = [initialized.as_raw_handle(), child.as_raw_handle()];
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, READY_TIMEOUT_MS + 30_000) } {
            WAIT_OBJECT_0 => retry_image_access(|| fs::remove_file(&old)),
            n if n == WAIT_OBJECT_0 + 1 => {
                retry_image_access(|| replace(&exe, &old, None))?;
                let mut cmd = Command::new(exe);
                if silent {
                    cmd.arg("--silent");
                }
                cmd.spawn()?;
                Ok(())
            }
            WAIT_TIMEOUT => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("启动超时，旧版保存在 {}", old.display()),
            )),
            _ => Err(io::Error::last_os_error()),
        }
    })())
}
