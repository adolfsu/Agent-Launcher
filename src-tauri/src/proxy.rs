use crate::models::{AgentEntry, AgentKind, ProxyConfig, ProxyStatus};
use crate::process;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
};

type Hkey = *mut c_void;
const HKEY_CURRENT_USER: Hkey = -2147483647isize as Hkey;
const KEY_QUERY_VALUE: u32 = 1;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;

const INTERNET_SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const INTERNET_OPTION_REFRESH: u32 = 37;
const INTERNET_OPTION_SETTINGS_CHANGED: u32 = 39;

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        root: Hkey,
        path: *const u16,
        options: u32,
        access: u32,
        key: *mut Hkey,
    ) -> u32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        reserved: *const u32,
        kind: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> u32;
    fn RegCloseKey(key: Hkey) -> u32;
    fn RegSetKeyValueW(
        root: Hkey,
        path: *const u16,
        name: *const u16,
        kind: u32,
        data: *const c_void,
        size: u32,
    ) -> u32;
}

#[link(name = "wininet")]
extern "system" {
    fn InternetSetOptionW(
        hinternet: *mut c_void,
        dwoption: u32,
        lpbuffer: *const c_void,
        dwbufferlength: u32,
    ) -> i32;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

struct RegKey(Hkey);
impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn read_reg_raw(subkey: &str, name: &str) -> Result<Option<(u32, Vec<u8>)>, String> {
    let mut handle = ptr::null_mut();
    let code = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut handle,
        )
    };
    if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    if code != ERROR_SUCCESS {
        return Err(format!("打开代理注册表失败：{code}"));
    }
    let key = RegKey(handle);
    let name_w = wide(name);
    let mut kind = 0u32;
    let mut bytes = Vec::new();
    loop {
        let mut len = bytes.len() as u32;
        let ptr_data = if bytes.is_empty() {
            ptr::null_mut()
        } else {
            bytes.as_mut_ptr()
        };
        let code = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr_data,
                &mut len,
            )
        };
        if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        if code != ERROR_MORE_DATA && code != ERROR_SUCCESS {
            return Err(format!("读取代理注册表值失败：{code}"));
        }
        if code == ERROR_SUCCESS && (len as usize) <= bytes.len() {
            bytes.truncate(len as usize);
            return Ok(Some((kind, bytes)));
        }
        bytes.resize(len as usize, 0);
    }
}

fn write_reg_dword(subkey: &str, name: &str, value: u32) -> Result<(), String> {
    let bytes = value.to_le_bytes();
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(name).as_ptr(),
            REG_DWORD,
            bytes.as_ptr().cast(),
            bytes.len() as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入系统代理开关失败：{code}"))
    }
}

fn write_reg_sz(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    let bytes: Vec<u8> = wide(value)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            bytes.as_ptr().cast(),
            bytes.len() as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入系统代理地址失败：{code}"))
    }
}

fn notify_system_proxy_changed() {
    unsafe {
        InternetSetOptionW(ptr::null_mut(), INTERNET_OPTION_SETTINGS_CHANGED, ptr::null(), 0);
        InternetSetOptionW(ptr::null_mut(), INTERNET_OPTION_REFRESH, ptr::null(), 0);
    }
}

pub fn read_system_proxy() -> Result<(bool, String), String> {
    let enabled = match read_reg_raw(INTERNET_SETTINGS_KEY, "ProxyEnable")? {
        Some((REG_DWORD, bytes)) if bytes.len() >= 4 => {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) != 0
        }
        _ => false,
    };
    let server = match read_reg_raw(INTERNET_SETTINGS_KEY, "ProxyServer")? {
        Some((REG_SZ, bytes)) if bytes.len() % 2 == 0 => {
            let mut u16s: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            while u16s.last() == Some(&0) {
                u16s.pop();
            }
            String::from_utf16(&u16s).unwrap_or_default()
        }
        _ => String::new(),
    };
    Ok((enabled, server))
}

pub fn set_system_proxy(enabled: bool, server: Option<&str>) -> Result<(), String> {
    if enabled {
        if let Some(addr) = server.map(str::trim).filter(|s| !s.is_empty()) {
            write_reg_sz(INTERNET_SETTINGS_KEY, "ProxyServer", addr)?;
        }
    }
    write_reg_dword(INTERNET_SETTINGS_KEY, "ProxyEnable", u32::from(enabled))?;
    notify_system_proxy_changed();
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct DetectedClashVerge {
    pub mixed_port: Option<u16>,
    pub external_controller: Option<String>,
    pub secret: Option<String>,
}

fn parse_yaml_scalar<'a>(content: &'a str, key: &str) -> Option<String> {
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Only match top-level keys (no leading indentation)
        if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix(key) else {
            continue;
        };
        let Some(after_colon) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let val = after_colon
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim();
        if !val.is_empty() && val != "null" && val != "~" {
            return Some(val.to_string());
        }
    }
    None
}

fn normalize_controller_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }
    if let Some(port) = trimmed.strip_prefix(':') {
        return Some(format!("http://127.0.0.1:{port}"));
    }
    let host_port = trimmed.replace("0.0.0.0:", "127.0.0.1:");
    Some(format!("http://{host_port}"))
}

fn clash_verge_config_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let base = PathBuf::from(appdata);
        dirs.push(base.join("io.github.clash-verge-rev.clash-verge-rev"));
        dirs.push(base.join("io.github.zzzgydi.clash-verge"));
    }
    dirs
}

pub fn detect_clash_verge_in(dir: &Path) -> DetectedClashVerge {
    let mut result = DetectedClashVerge::default();
    if let Ok(verge) = std::fs::read_to_string(dir.join("verge.yaml")) {
        if let Some(port_str) = parse_yaml_scalar(&verge, "verge_mixed_port") {
            if let Ok(port) = port_str.parse::<u16>() {
                result.mixed_port = Some(port);
            }
        }
    }
    for file in ["clash-verge.yaml", "config.yaml"] {
        if let Ok(cfg) = std::fs::read_to_string(dir.join(file)) {
            if result.mixed_port.is_none() {
                if let Some(port_str) = parse_yaml_scalar(&cfg, "mixed-port") {
                    if let Ok(port) = port_str.parse::<u16>() {
                        result.mixed_port = Some(port);
                    }
                }
            }
            if result.external_controller.is_none() {
                if let Some(ctrl) = parse_yaml_scalar(&cfg, "external-controller") {
                    result.external_controller = normalize_controller_url(&ctrl);
                }
            }
            if result.secret.is_none() {
                result.secret = parse_yaml_scalar(&cfg, "secret");
            }
        }
    }
    result
}

pub fn detect_clash_verge() -> DetectedClashVerge {
    for dir in clash_verge_config_dirs() {
        if dir.is_dir() {
            let detected = detect_clash_verge_in(&dir);
            if detected.mixed_port.is_some() || detected.external_controller.is_some() {
                return detected;
            }
        }
    }
    DetectedClashVerge::default()
}

pub fn resolve_vpn_agent<'a>(
    agents: &'a [AgentEntry],
    proxy_cfg: &ProxyConfig,
) -> Option<&'a AgentEntry> {
    if let Some(id) = proxy_cfg.vpn_agent_id.as_deref() {
        if let Some(found) = agents.iter().find(|a| a.id == id) {
            return Some(found);
        }
    }
    agents
        .iter()
        .find(|a| a.signature_id.as_deref() == Some("clash-verge"))
        .or_else(|| agents.iter().find(|a| a.kind == AgentKind::Vpn))
}

fn effective_proxy_server(proxy_cfg: &ProxyConfig, detected: &DetectedClashVerge) -> String {
    let configured = proxy_cfg.proxy_server.trim();
    if !configured.is_empty() && configured != "127.0.0.1:7897" {
        return configured.to_string();
    }
    if let Some(port) = detected.mixed_port {
        return format!("127.0.0.1:{port}");
    }
    if !configured.is_empty() {
        configured.to_string()
    } else {
        "127.0.0.1:7897".to_string()
    }
}

fn effective_mihomo_endpoint(
    proxy_cfg: &ProxyConfig,
    detected: &DetectedClashVerge,
) -> (Option<String>, Option<String>) {
    let url = proxy_cfg
        .mihomo_api_url
        .as_deref()
        .and_then(normalize_controller_url)
        .or_else(|| detected.external_controller.clone())
        .or_else(|| Some("http://127.0.0.1:9097".to_string()));
    let secret = proxy_cfg
        .mihomo_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| detected.secret.clone());
    (url, secret)
}

fn build_local_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(900))
        .build()
        .map_err(|e| format!("创建本地 HTTP 客户端失败：{e}"))
}

async fn query_mihomo_mode(base_url: &str, secret: Option<&str>) -> Option<String> {
    let client = build_local_client().ok()?;
    let url = format!("{}/configs", base_url.trim_end_matches('/'));
    let mut req = client.get(url);
    if let Some(s) = secret.filter(|s| !s.is_empty()) {
        req = req.bearer_auth(s);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    json.get("mode")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase())
}

pub async fn set_mihomo_mode(
    proxy_cfg: &ProxyConfig,
    mode: &str,
) -> Result<String, String> {
    let normalized = match mode.trim().to_lowercase().as_str() {
        "rule" => "rule",
        "global" => "global",
        "direct" => "direct",
        other => return Err(format!("不支持的代理模式：{other}")),
    };
    let detected = detect_clash_verge();
    let (Some(base_url), secret) = effective_mihomo_endpoint(proxy_cfg, &detected) else {
        return Err("未找到 Clash Verge / Mihomo 控制接口地址".into());
    };
    let client = build_local_client()?;
    let url = format!("{}/configs", base_url.trim_end_matches('/'));
    let mut req = client
        .patch(url)
        .header("Content-Type", "application/json")
        .body(format!(r#"{{"mode":"{normalized}"}}"#));
    if let Some(s) = secret.as_deref().filter(|s| !s.is_empty()) {
        req = req.bearer_auth(s);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接 Clash Verge 控制接口失败（请确认 Clash Verge 已启动）：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "切换代理模式失败（HTTP {}），请检查控制接口密钥设置",
            resp.status().as_u16()
        ));
    }
    Ok(normalized.to_string())
}

pub async fn get_proxy_status(
    agents: &[AgentEntry],
    proxy_cfg: &ProxyConfig,
) -> Result<ProxyStatus, String> {
    let (enabled, reg_server) = read_system_proxy()?;
    let detected = detect_clash_verge();
    let server = if !reg_server.trim().is_empty() {
        reg_server
    } else {
        effective_proxy_server(proxy_cfg, &detected)
    };
    let vpn_agent = resolve_vpn_agent(agents, proxy_cfg);
    let vpn_running = if let Some(agent) = vpn_agent {
        process::get_agent_statuses(std::slice::from_ref(agent))
            .first()
            .map(|s| s.running)
            .unwrap_or(false)
    } else {
        false
    };
    let (base_url, secret) = effective_mihomo_endpoint(proxy_cfg, &detected);
    let mihomo_mode = match base_url.as_deref() {
        Some(url) => query_mihomo_mode(url, secret.as_deref()).await,
        None => None,
    };

    Ok(ProxyStatus {
        enabled,
        server,
        vpn_running,
        vpn_agent_id: vpn_agent.map(|a| a.id.clone()),
        vpn_agent_name: vpn_agent.map(|a| a.name.clone()),
        mihomo_reachable: mihomo_mode.is_some(),
        mihomo_mode,
    })
}

pub async fn toggle_system_proxy(
    agents: &[AgentEntry],
    proxy_cfg: &ProxyConfig,
    enable: bool,
) -> Result<ProxyStatus, String> {
    let detected = detect_clash_verge();
    let server = effective_proxy_server(proxy_cfg, &detected);

    if enable {
        if let Some(vpn_agent) = resolve_vpn_agent(agents, proxy_cfg) {
            let running = process::get_agent_statuses(std::slice::from_ref(vpn_agent))
                .first()
                .map(|s| s.running)
                .unwrap_or(false);
            if !running {
                process::start_agent(vpn_agent, None)?;
                tokio::time::sleep(Duration::from_millis(800)).await;
            }
        }
        set_system_proxy(true, Some(&server))?;
    } else {
        set_system_proxy(false, None)?;
    }

    get_proxy_status(agents, proxy_cfg).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clash_verge_yaml_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("verge.yaml"),
            "verge_mixed_port: 7897\nlanguage: zh\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("clash-verge.yaml"),
            "mixed-port: 7890\nexternal-controller: 127.0.0.1:9097\nsecret: 'my-secret'\n",
        )
        .unwrap();
        let detected = detect_clash_verge_in(dir.path());
        assert_eq!(detected.mixed_port, Some(7897));
        assert_eq!(
            detected.external_controller.as_deref(),
            Some("http://127.0.0.1:9097")
        );
        assert_eq!(detected.secret.as_deref(), Some("my-secret"));
    }

    #[test]
    fn normalizes_controller_urls() {
        assert_eq!(
            normalize_controller_url(":9097").as_deref(),
            Some("http://127.0.0.1:9097")
        );
        assert_eq!(
            normalize_controller_url("0.0.0.0:9090").as_deref(),
            Some("http://127.0.0.1:9090")
        );
        assert_eq!(
            normalize_controller_url("http://127.0.0.1:9097/").as_deref(),
            Some("http://127.0.0.1:9097")
        );
    }
}
