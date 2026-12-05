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
};
use tempfile::NamedTempFile;
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    Storage::FileSystem::ReplaceFileW,
    System::Threading::{
        CreateEventW, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects,
        WaitForSingleObject, EVENT_MODIFY_STATE, PROCESS_SYNCHRONIZE,
    },
};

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
    exe.with_file_name(format!(".agent-launcher-previous-{id}.tmp"))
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
            fs::rename(&old, exe)?;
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
        fs::rename(&old, exe).map_err(|rollback| {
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
pub fn wait_for_previous() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(AFTER_UPDATE)) {
        return Ok(());
    }
    wait_args(args, &std::env::current_exe()?)
}

fn wait_args(mut args: impl Iterator<Item = std::ffi::OsString>, exe: &Path) -> io::Result<()> {
    let pid: u32 = args
        .next()
        .and_then(|v| v.to_str()?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let id: Uuid = args
        .next()
        .and_then(|v| v.to_str()?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let parent = owned(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) })?;
    let ready = owned(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event_name(id).as_ptr()) })?;
    if unsafe { SetEvent(ready.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { WaitForSingleObject(parent.as_raw_handle(), 60_000) } != WAIT_OBJECT_0 {
        return Err(io::Error::other("旧版没有按时退出"));
    }
    let _ = fs::remove_file(backup(exe, id));
    Ok(())
}
