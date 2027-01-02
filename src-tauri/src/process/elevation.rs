use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED},
    UI::{
        Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
            SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

pub(crate) const CANCELLED: &str = "已取消管理员授权";

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

// ShellExecuteEx takes one parameter string. Follow Windows argv rules for
// embedded quotes, trailing backslashes and empty arguments, without a shell.
fn parameters(cmd: &Command) -> Vec<u16> {
    const SLASH: u16 = b'\\' as u16;
    const QUOTE: u16 = b'"' as u16;
    let mut line = Vec::new();
    for arg in cmd.get_args() {
        if !line.is_empty() {
            line.push(b' ' as u16);
        }
        let quoted = arg.is_empty() || arg.encode_wide().any(|c| c == 32 || c == 9);
        if quoted {
            line.push(QUOTE);
        }
        let mut slashes = 0;
        for c in arg.encode_wide() {
            if c == QUOTE {
                line.extend(std::iter::repeat_n(SLASH, slashes + 1));
            }
            line.push(c);
            slashes = if c == SLASH { slashes + 1 } else { 0 };
        }
        if quoted {
            line.extend(std::iter::repeat_n(SLASH, slashes));
            line.push(QUOTE);
        }
    }
    line.push(0);
    line
}

fn run_as(cmd: &Command) -> io::Result<OwnedHandle> {
    let _apartment = crate::store_app::Apartment::enter().map_err(io::Error::other)?;
    let file = wide(cmd.get_program());
    let args = parameters(cmd);
    let dir = cmd.get_current_dir().map(|d| wide(d.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: windows_sys::w!("runas"),
        lpFile: file.as_ptr(),
        lpParameters: args.as_ptr(),
        lpDirectory: dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("Windows 未返回启动进程句柄"));
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

fn launch<T>(
    admin: bool,
    cmd: &mut Command,
    normal: impl FnOnce(&mut Command) -> io::Result<T>,
    elevated: impl FnOnce(&Command) -> io::Result<T>,
) -> Result<T, String> {
    let result = if admin {
        elevated(cmd)
    } else {
        match normal(cmd) {
            Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) => elevated(cmd),
            result => result,
        }
    };
    result.map_err(|e| {
        if e.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            return CANCELLED.into();
        }
        format!("启动 {} 失败：{e}", cmd.get_program().to_string_lossy())
    })
}

pub(crate) fn spawn_target(
    cmd: &mut Command,
    admin: bool,
    prompting: impl FnOnce(),
) -> Result<OwnedHandle, String> {
    launch(
        admin,
        cmd,
        |cmd| cmd.spawn().map(OwnedHandle::from),
        |cmd| {
            prompting();
            run_as(cmd)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_elevates_for_740_or_explicit_choice() {
        let mut cmd = Command::new("fixture.exe");
        cmd.arg("with spaces").current_dir(r"D:\测试");
        assert_eq!(launch(false, &mut cmd, |_| Ok(1), |_| panic!()).unwrap(), 1);
        assert_eq!(launch(true, &mut cmd, |_| panic!(), |_| Ok(2)).unwrap(), 2);
        let failure = |code| Err::<i32, _>(io::Error::from_raw_os_error(code));
        assert_eq!(
            launch(
                false,
                &mut cmd,
                |_| failure(740),
                |c| {
                    assert_eq!(
                        c.get_current_dir().unwrap(),
                        std::path::Path::new(r"D:\测试")
                    );
                    assert_eq!(c.get_args().next().unwrap(), "with spaces");
                    Ok(2)
                }
            )
            .unwrap(),
            2
        );
        assert!(launch(false, &mut cmd, |_| failure(5), |_| panic!()).is_err());
        let err = launch(false, &mut cmd, |_| failure(740), |_| failure(1223)).unwrap_err();
        assert_eq!(err, "已取消管理员授权");
    }

    #[test]
    fn shell_arguments_round_trip() {
        let mut cmd = Command::new("fixture.exe");
        let args = [
            "",
            "a b",
            "中文",
            "a\tb",
            "a\"b",
            "x\\\"q",
            "end space\\",
            "&%PATH%",
        ];
        cmd.args(args);
        let line = parameters(&cmd);
        let raw = String::from_utf16(&line[..line.len() - 1]).unwrap();
        assert_eq!(super::super::parse_windows_args(&raw).unwrap(), args);
    }
}
