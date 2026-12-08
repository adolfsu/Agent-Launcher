use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CoAllowSetForegroundWindow, CoCreateInstance, CoInitializeEx, CoUninitialize,
            CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            ApplicationActivationManager, IApplicationActivationManager, IShellItem,
            SHCreateItemFromParsingName, AO_NONE,
        },
    },
};

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

pub(crate) struct StoreApp {
    manager: IApplicationActivationManager,
    id: HSTRING,
    // Drop the COM interface before releasing the apartment on this thread.
    _apartment: Apartment,
}

impl StoreApp {
    pub fn prepare(path: &str) -> Result<Self, String> {
        let (family, app) = crate::icons::appx_identity(path).ok_or("商店应用启动标识无效")?;
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr != RPC_E_CHANGED_MODE {
                hr.ok().map_err(|e| e.to_string())?;
            }
            let apartment = Apartment(hr.is_ok());
            let _: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)
                .map_err(|e| format!("系统未能解析已安装应用 {family}!{app}：{e}"))?;
            let manager: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                    .map_err(|e| format!("无法连接 Windows 应用激活服务：{e}"))?;
            let _ = CoAllowSetForegroundWindow(&manager, None);
            Ok(Self {
                manager,
                id: HSTRING::from(format!("{family}!{app}")),
                _apartment: apartment,
            })
        }
    }

    pub fn activate(&self, args: &str) -> Result<u32, String> {
        let args = HSTRING::from(args);
        unsafe {
            self.manager
                .ActivateApplication(&self.id, PCWSTR(args.as_ptr()), AO_NONE)
        }
        .map_err(|e| format!("Windows 激活商店应用失败：{e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "read-only check requiring the installed Codex Store package"]
    fn resolves_installed_codex_without_activation() {
        StoreApp::prepare(crate::registry::CODEX_DESKTOP_APPX).unwrap();
        assert!(
            StoreApp::prepare(r"shell:AppsFolder\AgentLauncher.Missing_123456789abcd!App").is_err()
        );
    }
}
