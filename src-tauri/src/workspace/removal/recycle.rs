use super::*;
use windows::{
    core::HSTRING,
    Win32::{System::Com::*, UI::Shell::*},
};

// Shell recycle-only operation on an STA. Never retry as a permanent deletion.
pub(super) fn recycle(path: &str) -> Result<(), String> {
    if !plain_local(path) || !Path::new(path).exists() {
        return Err("无法验证回收目标".into());
    }
    let drive = path[..3].encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) } != 3 {
        return Err("只允许回收本机固定盘上的文件".into());
    }
    let target = path.to_string();
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        let _guard = Apartment;
        let transfer = || -> windows::core::Result<bool> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_ALLOWUNDO
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOF_NOCONFIRMATION
                    | FOFX_EARLYFAILURE,
            )?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(&target), None)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        };
        if transfer().map_err(|e| e.to_string())?
            && matches!(Path::new(&target).try_exists(), Ok(false))
        {
            Ok(())
        } else {
            Err("回收站未接收，未继续清理".into())
        }
    })
    .join()
    .map_err(|_| "回收站操作中断".to_owned())?
}
