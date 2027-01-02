use std::{io, mem::size_of, path::Path};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_NOT_SUPPORTED, HWND, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_CONNECTIONS,
    },
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{
        Shell::*,
        WindowsAndMessaging::{LoadIconW, IDI_INFORMATION},
    },
};

fn audio_relay(pid: u32) -> io::Result<bool> {
    let mut name = [0u16; 1024];
    let mut len = name.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ok = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len);
        let error = io::Error::last_os_error();
        CloseHandle(handle);
        if ok == 0 {
            return Err(error);
        }
    }
    let path = String::from_utf16_lossy(&name[..len as usize]);
    Ok(Path::new(&path)
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("AudioRelay.exe")))
}

// Local backend sockets and other programs using the same port are not the phone.
pub(super) fn connected() -> io::Result<bool> {
    const IPV4: u32 = 2;
    const IPV6: u32 = 23;
    const ESTABLISHED: u32 = 5;
    let mut buffer = vec![0u32; 1024];
    for family in [IPV4, IPV6] {
        let bytes = loop {
            let mut size = (buffer.len() * 4) as u32;
            let result = unsafe {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                    0,
                    family,
                    TCP_TABLE_OWNER_PID_CONNECTIONS,
                    0,
                )
            };
            match result {
                NO_ERROR => break size as usize,
                ERROR_INSUFFICIENT_BUFFER if size as usize > buffer.len() * 4 => {
                    buffer.resize((size as usize).div_ceil(4) + 64, 0)
                }
                ERROR_NOT_SUPPORTED if family == IPV6 => return Ok(false),
                _ => return Err(io::Error::from_raw_os_error(result as i32)),
            }
        };
        let row_size = if family == IPV4 {
            size_of::<MIB_TCPROW_OWNER_PID>()
        } else {
            size_of::<MIB_TCP6ROW_OWNER_PID>()
        };
        let count = buffer[0] as usize;
        if count > bytes.min(buffer.len() * 4).saturating_sub(4) / row_size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for index in 0..count {
            // Both MIB tables start with a DWORD count and have DWORD-aligned rows.
            let (state, port, pid) = unsafe {
                let row = buffer.as_ptr().add(1 + index * row_size / 4);
                if family == IPV4 {
                    let r = &*row.cast::<MIB_TCPROW_OWNER_PID>();
                    (r.dwState, r.dwRemotePort, r.dwOwningPid)
                } else {
                    let r = &*row.cast::<MIB_TCP6ROW_OWNER_PID>();
                    (r.dwState, r.dwRemotePort, r.dwOwningPid)
                }
            };
            if state == ESTABLISHED && u16::from_be(port as u16) == 59100 && audio_relay(pid)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// A portable EXE has no installed toast identity. Use a short-lived Shell notification
// attached to the hidden panel without activating it or changing keyboard focus.
pub(super) fn balloon(hwnd: HWND, message: &str) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 59100,
        uFlags: NIF_INFO | NIF_ICON | NIF_TIP,
        hIcon: unsafe { LoadIconW(std::ptr::null_mut(), IDI_INFORMATION) },
        dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
        ..Default::default()
    };
    for (out, text) in [
        (data.szInfo.as_mut_slice(), message),
        (data.szInfoTitle.as_mut_slice(), "AudioRelay"),
        (data.szTip.as_mut_slice(), "Agent Launcher"),
    ] {
        for (slot, c) in out.iter_mut().zip(text.encode_utf16()) {
            *slot = c;
        }
    }
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
    let handle = hwnd as usize;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: handle as HWND,
            uID: 59100,
            ..Default::default()
        };
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    });
}
