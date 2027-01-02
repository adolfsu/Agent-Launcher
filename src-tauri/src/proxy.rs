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

fn write_reg_value(subkey: &str, name: &str, kind: u32, bytes: &[u8]) -> Result<(), String> {
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(name).as_ptr(),
            kind,
            bytes.as_ptr().cast(),
            bytes.len() as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入系统代理 {name} 失败：{code}"))
    }
}

fn write_reg_sz(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    let bytes: Vec<u8> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
    write_reg_value(subkey, name, REG_SZ, &bytes)
}

fn notify_system_proxy_changed() {
    unsafe {
        InternetSetOptionW(
            ptr::null_mut(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            ptr::null(),
            0,
        );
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
                .as_chunks::<2>()
                .0
                .iter()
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

fn set_system_proxy(enabled: bool, server: Option<&str>) -> Result<(), String> {
    let key = INTERNET_SETTINGS_KEY;
    let previous = if let Some(addr) = server {
        let value = read_reg_raw(key, "ProxyServer")?;
        write_reg_sz(key, "ProxyServer", addr)?;
        Some(value)
    } else {
        None
    };
    if let Err(err) = write_reg_value(
        key,
        "ProxyEnable",
        REG_DWORD,
        &u32::from(enabled).to_le_bytes(),
    ) {
        if let Some(previous) = previous {
            let rollback = match previous {
                Some((kind, value)) => write_reg_value(key, "ProxyServer", kind, &value),
                None => {
                    use windows_sys::Win32::System::Registry::{
                        RegDeleteKeyValueW, HKEY_CURRENT_USER,
                    };
                    let code = unsafe {
                        RegDeleteKeyValueW(
                            HKEY_CURRENT_USER,
                            wide(key).as_ptr(),
                            wide("ProxyServer").as_ptr(),
                        )
                    };
                    if matches!(code, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND) {
                        Ok(())
                    } else {
                        Err(code.to_string())
                    }
                }
            };
            if let Err(e) = rollback {
                return Err(format!("{err}；恢复原代理地址失败：{e}"));
            }
        }
        return Err(err);
    }
    notify_system_proxy_changed();
    Ok(())
}

#[derive(Default)]
pub struct DetectedClashVerge {
    pub mixed_port: Option<u16>,
    http: Option<reqwest::Url>,
    pipe: Option<String>,
    secret: Option<String>,
    has_runtime_config: bool,
}

fn parse_yaml_scalar(content: &str, key: &str) -> Option<String> {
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
        let value = after_colon.trim();
        let scalar = if let Some(after) = value.strip_prefix('\'') {
            let end = after.rfind('\'')?;
            after[..end].replace("''", "'")
        } else if value.starts_with('"') {
            // JSON string escaping covers the double-quoted paths emitted by Clash.
            serde_json::Deserializer::from_str(value)
                .into_iter::<String>()
                .next()?
                .ok()?
        } else {
            let end = value
                .char_indices()
                .find(|(i, c)| *c == '#' && (*i == 0 || value[..*i].ends_with(char::is_whitespace)))
                .map_or(value.len(), |(i, _)| i);
            let plain = value[..end].trim();
            if matches!(plain, "null" | "~") {
                return None;
            }
            plain.to_owned()
        };
        return (!scalar.is_empty()).then_some(scalar);
    }
    None
}

fn normalize_controller_url(raw: &str) -> Option<reqwest::Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\\') {
        return None;
    }
    let mut url = if raw.contains("://") {
        reqwest::Url::parse(raw)
    } else if let Some(port) = raw.strip_prefix(':') {
        reqwest::Url::parse(&format!("http://127.0.0.1:{port}"))
    } else {
        reqwest::Url::parse(&format!("http://{raw}"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "0.0.0.0" => url.set_host(Some("127.0.0.1")).ok()?,
        "[::]" => url.set_host(Some("[::1]")).ok()?,
        _ => {}
    }
    let path = format!("{}/configs", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Some(url)
}

fn local_pipe(path: &str) -> Option<String> {
    let path = path.trim();
    let name = path.get(9..)?;
    if !path.get(..9)?.eq_ignore_ascii_case(r"\\.\pipe\")
        || name.is_empty()
        || name.contains(['\\', '/', '\0'])
        || matches!(name, "." | "..")
    {
        return None;
    }
    Some(path.to_ascii_lowercase())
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
    // A generated runtime file is authoritative, even when it explicitly disables TCP.
    // Never combine its address or credentials with values from an older template.
    let runtime = match std::fs::read_to_string(dir.join("clash-verge.yaml")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::read_to_string(dir.join("config.yaml"))
        }
        other => other,
    };
    let cfg = match runtime {
        Ok(cfg) => cfg,
        Err(e) => {
            result.has_runtime_config = e.kind() != std::io::ErrorKind::NotFound;
            return result;
        }
    };
    result.has_runtime_config = true;
    if result.mixed_port.is_none() {
        if let Some(port_str) = parse_yaml_scalar(&cfg, "mixed-port") {
            if let Ok(port) = port_str.parse::<u16>() {
                result.mixed_port = Some(port);
            }
        }
    }
    result.pipe = parse_yaml_scalar(&cfg, "external-controller-pipe")
        .as_deref()
        .and_then(local_pipe);
    result.http = parse_yaml_scalar(&cfg, "external-controller")
        .as_deref()
        .and_then(normalize_controller_url);
    result.secret = parse_yaml_scalar(&cfg, "secret");
    result
}

pub fn detect_clash_verge() -> DetectedClashVerge {
    for dir in clash_verge_config_dirs() {
        if dir.is_dir() {
            let detected = detect_clash_verge_in(&dir);
            if detected.mixed_port.is_some() || detected.has_runtime_config {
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
    if !configured.is_empty() && (proxy_cfg.proxy_server_manual || configured != "127.0.0.1:7897") {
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

#[derive(Clone, PartialEq, Eq)]
enum Transport {
    Pipe(String),
    Http(reqwest::Url),
}

struct Controller {
    transport: Transport,
    secret: Option<String>,
}

impl Controller {
    fn resolve(cfg: &ProxyConfig, detected: &DetectedClashVerge) -> Result<Self, String> {
        let pipe = detected.pipe.clone().map(Transport::Pipe);
        let http = detected.http.clone().map(Transport::Http);
        let manual = cfg
            .mihomo_api_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let transport = if let Some(addr) = manual {
            local_pipe(addr)
                .map(Transport::Pipe)
                .or_else(|| normalize_controller_url(addr).map(Transport::Http))
                .ok_or("Mihomo 控制接口地址无效")?
        } else {
            pipe.clone()
                .or_else(|| http.clone())
                .or_else(|| {
                    // Preserve the original default for standalone installations only.
                    // An existing runtime file may deliberately disable its HTTP listener.
                    if detected.has_runtime_config {
                        None
                    } else {
                        normalize_controller_url("127.0.0.1:9097").map(Transport::Http)
                    }
                })
                .ok_or("未找到运行配置中的 Mihomo 控制接口，请在设置中指定地址")?
        };
        let same_target = Some(&transport) == pipe.as_ref() || Some(&transport) == http.as_ref();
        let manual_secret = cfg
            .mihomo_secret_dpapi
            .as_deref()
            .map(crate::credentials::unprotect)
            .transpose()?;
        let secret =
            manual_secret.or_else(|| same_target.then(|| detected.secret.clone()).flatten());
        Ok(Self { transport, secret })
    }

    fn request(&self, method: reqwest::Method) -> Result<reqwest::RequestBuilder, String> {
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(1500));
        let url = match &self.transport {
            Transport::Pipe(name) => {
                builder = builder.windows_named_pipe(name.as_str());
                // The pipe connector ignores DNS; HTTP still needs an origin-form request target.
                "http://localhost/configs"
            }
            Transport::Http(url) => url.as_str(),
        };
        let mut request = builder
            .build()
            .map_err(|e| format!("创建控制接口客户端失败：{e}"))?
            .request(method, url);
        if let Some(secret) = &self.secret {
            request = request.bearer_auth(secret);
        }
        Ok(request)
    }
}

async fn query_mihomo_mode(controller: &Controller) -> Option<String> {
    let mut resp = controller
        .request(reqwest::Method::GET)
        .ok()?
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    const LIMIT: usize = 256 * 1024;
    if resp.content_length().is_some_and(|n| n > LIMIT as u64) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if chunk.len() > LIMIT - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    #[derive(serde::Deserialize)]
    struct ConfigMode {
        mode: String,
    }
    serde_json::from_slice::<ConfigMode>(&body)
        .ok()
        .map(|v| v.mode.to_lowercase())
}

pub async fn set_mihomo_mode(proxy_cfg: &ProxyConfig, mode: &str) -> Result<String, String> {
    let normalized = match mode.trim().to_lowercase().as_str() {
        "rule" => "rule",
        "global" => "global",
        "direct" => "direct",
        other => return Err(format!("不支持的代理模式：{other}")),
    };
    let detected = detect_clash_verge();
    let controller = Controller::resolve(proxy_cfg, &detected)?;
    patch_mode(&controller, normalized).await?;
    Ok(normalized.to_string())
}

async fn patch_mode(controller: &Controller, normalized: &str) -> Result<(), String> {
    let req = controller
        .request(reqwest::Method::PATCH)?
        .header("Content-Type", "application/json")
        .body(format!(r#"{{"mode":"{normalized}"}}"#));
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
    Ok(())
}

pub(crate) async fn vpn_running(
    agent: &AgentEntry,
    sampler: Option<&crate::status::StatusSampler>,
) -> Result<bool, String> {
    if let Some(sampler) = sampler {
        if let Some(running) = sampler.recent_running(agent).await {
            return Ok(running);
        }
    }
    let agent = agent.clone();
    tauri::async_runtime::spawn_blocking(move || {
        process::get_agent_statuses(&[agent])
            .first()
            .is_some_and(|s| s.running)
    })
    .await
    .map_err(|e| format!("读取代理进程失败：{e}"))
}

pub async fn get_proxy_status(
    agents: &[AgentEntry],
    proxy_cfg: &ProxyConfig,
    sampler: Option<&crate::status::StatusSampler>,
) -> Result<ProxyStatus, String> {
    let (enabled, reg_server) = read_system_proxy()?;
    let detected = detect_clash_verge();
    let server = if enabled && !reg_server.trim().is_empty() {
        reg_server
    } else {
        effective_proxy_server(proxy_cfg, &detected)
    };
    let vpn_agent = resolve_vpn_agent(agents, proxy_cfg);
    let vpn_running = if let Some(agent) = vpn_agent {
        vpn_running(agent, sampler).await?
    } else {
        false
    };
    let mihomo_mode = match Controller::resolve(proxy_cfg, &detected) {
        Ok(controller) => query_mihomo_mode(&controller).await,
        Err(_) => None,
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
    if enable {
        let before = read_system_proxy()?;
        let lease = ProxyLease::load()?;
        let server = effective_proxy_server(proxy_cfg, &detect_clash_verge());
        let targets = proxy_targets(&server)?;
        let vpn = resolve_vpn_agent(agents, proxy_cfg);
        if let Some(vpn_agent) = vpn {
            if !vpn_running(vpn_agent, None).await? {
                let target = vpn_agent.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    process::start_agent(&target, None, false)
                })
                .await
                .map_err(|e| e.to_string())??;
            }
        }
        enable_when_ready(&targets, Duration::from_secs(8), || {
            let current = read_system_proxy()?;
            if current != before && !(current.0 && current.1.eq_ignore_ascii_case(&server)) {
                return Err("等待端口期间系统代理已改变，请重新确认".into());
            }
            if let Some(agent) = vpn {
                let owned = lease.as_ref().filter(|l| l.owns(&before));
                if owned.is_some() || !before.0 || !before.1.eq_ignore_ascii_case(&server) {
                    let next = ProxyLease {
                        agent_id: agent.id.clone(),
                        server: server.clone(),
                        previous: owned.map(|l| &l.previous).unwrap_or(&before).clone(),
                    };
                    crate::storage::write_json(&ProxyLease::path(), &next)
                        .map_err(|e| format!("保存系统代理还原信息失败：{e}"))?;
                }
            }
            if let Err(e) = set_system_proxy(true, Some(&server)) {
                if let Some(old) = lease {
                    crate::storage::write_json(&ProxyLease::path(), &old)
                        .map_err(|err| format!("{e}；恢复代理记录失败：{err}"))?;
                } else {
                    ProxyLease::clear()?;
                }
                return Err(e);
            }
            Ok(())
        })
        .await?;
    } else {
        set_system_proxy(false, None)?;
        ProxyLease::clear()?;
    }

    get_proxy_status(agents, proxy_cfg, None).await
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ProxyLease {
    agent_id: String,
    server: String,
    previous: (bool, String),
}

impl ProxyLease {
    fn path() -> PathBuf {
        crate::storage::config_path().with_file_name("managed-proxy.json")
    }
    fn load() -> Result<Option<Self>, String> {
        match std::fs::read(Self::path()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| format!("系统代理还原记录损坏：{e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("读取系统代理还原记录失败：{e}")),
        }
    }
    fn clear() -> Result<(), String> {
        match std::fs::remove_file(Self::path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
    fn owns(&self, current: &(bool, String)) -> bool {
        current.0 && current.1.eq_ignore_ascii_case(&self.server)
    }
    fn restore_if_owned(
        &self,
        current: &(bool, String),
        apply: impl FnOnce(bool, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.owns(current) {
            apply(self.previous.0, &self.previous.1)?;
        }
        Ok(())
    }
    pub fn for_agent(id: &str) -> Result<Option<Self>, String> {
        Ok(Self::load()?.filter(|lease| lease.agent_id == id))
    }

    pub fn before_stop(
        id: &str,
        agents: &[AgentEntry],
        cfg: &ProxyConfig,
    ) -> Result<Option<Self>, String> {
        if let Some(lease) = Self::for_agent(id)? {
            return Ok(Some(lease));
        }
        if resolve_vpn_agent(agents, cfg).is_some_and(|a| a.id == id) {
            let current = read_system_proxy()?;
            if current.0
                && current
                    .1
                    .eq_ignore_ascii_case(&effective_proxy_server(cfg, &detect_clash_verge()))
            {
                return Err("系统代理仍在使用此客户端。请先关闭系统代理，再停止客户端。".into());
            }
        }
        Ok(None)
    }
    pub fn restore(self) -> Result<(), String> {
        self.restore_if_owned(&read_system_proxy()?, |enabled, server| {
            set_system_proxy(enabled, Some(server))
        })?;
        Self::clear()
    }
}

pub(crate) fn validate_settings(cfg: &ProxyConfig) -> Result<(), String> {
    proxy_targets(&cfg.proxy_server)?;
    if let Some(addr) = &cfg.mihomo_api_url {
        if local_pipe(addr).is_none() && normalize_controller_url(addr).is_none() {
            return Err("Mihomo 控制接口地址无效".into());
        }
    }
    Ok(())
}

// Windows accepts a single host:port or a semicolon-separated per-protocol list.
fn proxy_targets(server: &str) -> Result<Vec<(String, u16)>, String> {
    let mut targets = Vec::new();
    let per_protocol = server.contains('=');
    for spec in server.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let authority = if per_protocol {
            let (scheme, address) = spec.split_once('=').ok_or("代理地址格式无效")?;
            if !matches!(
                scheme.trim().to_ascii_lowercase().as_str(),
                "http" | "https" | "ftp" | "socks"
            ) {
                return Err("不支持的系统代理协议".into());
            }
            address.trim()
        } else {
            if !targets.is_empty() {
                return Err("多个代理地址需要标明协议".into());
            }
            spec
        };
        let (host, port) = authority
            .rsplit_once(':')
            .ok_or("代理地址须包含主机和端口")?;
        let port = port
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or("代理端口无效")?;
        let host = if let Some(host) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
            host.parse::<std::net::Ipv6Addr>()
                .map_err(|_| "IPv6 代理地址无效")?
                .to_string()
        } else {
            if host.is_empty()
                || host
                    .chars()
                    .any(|c| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_')))
            {
                return Err("代理主机名无效".into());
            }
            host.to_owned()
        };
        let target = (host, port);
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    if targets.is_empty() {
        return Err("未配置系统代理地址".into());
    }
    Ok(targets)
}

async fn enable_when_ready(
    targets: &[(String, u16)],
    budget: Duration,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let probe = async {
        loop {
            let mut ready = true;
            for (host, port) in targets {
                let connect = tokio::net::TcpStream::connect((host.as_str(), *port));
                if !matches!(
                    tokio::time::timeout(Duration::from_millis(600), connect).await,
                    Ok(Ok(_))
                ) {
                    ready = false;
                    break;
                }
            }
            if ready {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::time::timeout(budget, probe)
        .await
        .map_err(|_| "代理端口未就绪，已保留原系统代理设置；请检查客户端和端口")?;
    commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_default_port_survives_reload_and_legacy_settings_still_detect() {
        let detected = DetectedClashVerge {
            mixed_port: Some(9000),
            ..Default::default()
        };
        let mut cfg: ProxyConfig =
            serde_json::from_str(r#"{"proxy_server":"127.0.0.1:7897"}"#).unwrap();
        assert_eq!(effective_proxy_server(&cfg, &detected), "127.0.0.1:9000");
        cfg.proxy_server_manual = true;
        let cfg = crate::edited_proxy_config(cfg, &ProxyConfig::default()).unwrap();
        let saved = serde_json::to_string(&cfg).unwrap();
        let cfg = serde_json::from_str(&saved).unwrap();
        assert_eq!(effective_proxy_server(&cfg, &detected), "127.0.0.1:7897");
        let mut cleared = cfg.clone();
        cleared.proxy_server = " ".into();
        let cleared = crate::edited_proxy_config(cleared, &cfg).unwrap();
        assert!(!cleared.proxy_server_manual);
        assert_eq!(
            effective_proxy_server(&cleared, &detected),
            "127.0.0.1:9000"
        );
    }

    #[test]
    fn owned_proxy_restores_only_while_its_address_is_active() {
        let lease = ProxyLease {
            agent_id: "test".into(),
            server: "localhost:9000".into(),
            previous: (true, "localhost:8000".into()),
        };
        for (enabled, server, restore) in [
            (true, "LOCALHOST:9000", true),
            (false, "localhost:9000", false),
            (true, "localhost:1234", false),
        ] {
            let mut restored = None;
            lease
                .restore_if_owned(&(enabled, server.into()), |on, address| {
                    restored = Some((on, address.to_owned()));
                    Ok(())
                })
                .unwrap();
            assert_eq!(restored, restore.then(|| lease.previous.clone()));
        }
    }

    #[test]
    fn polling_recovers_after_malformed_and_oversized_chunked_responses() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = normalize_controller_url(&listener.local_addr().unwrap().to_string()).unwrap();
        let server = std::thread::spawn(move || {
            for body in [
                b"{}?".to_vec(),
                vec![b' '; 256 * 1024 + 1],
                br#"{"mode":"Rule"}"#.to_vec(),
            ] {
                let (mut conn, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                let mut received = 0;
                while !request[..received].ends_with(b"\r\n\r\n") {
                    let count = conn.read(&mut request[received..]).unwrap();
                    assert!(count > 0, "incomplete test request");
                    received += count;
                }
                write!(conn, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n", body.len()).unwrap();
                conn.write_all(&body).unwrap();
                let _ = conn.write_all(b"\r\n0\r\n\r\n");
            }
        });
        tauri::async_runtime::block_on(async {
            let controller = Controller {
                transport: Transport::Http(url),
                secret: None,
            };
            for expected in [None, None, Some("rule")] {
                assert_eq!(query_mihomo_mode(&controller).await.as_deref(), expected);
            }
        });
        server.join().unwrap();
    }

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
            detected.http.as_ref().map(reqwest::Url::as_str),
            Some("http://127.0.0.1:9097/configs")
        );
        assert_eq!(detected.secret.as_deref(), Some("my-secret"));
    }

    #[test]
    fn normalizes_controller_urls() {
        for raw in [":9097", "0.0.0.0:9097", "http://127.0.0.1:9097/"] {
            assert_eq!(
                normalize_controller_url(raw).unwrap().as_str(),
                "http://127.0.0.1:9097/configs"
            );
        }
    }

    #[test]
    fn default_http_is_only_used_in_the_absence_of_a_runtime_config() {
        let cfg = ProxyConfig::default();
        let mut detected = DetectedClashVerge {
            secret: Some("unbound".into()),
            ..Default::default()
        };
        let controller = Controller::resolve(&cfg, &detected).unwrap();
        assert!(
            matches!(&controller.transport, Transport::Http(url) if url.as_str() == "http://127.0.0.1:9097/configs")
        );
        assert!(controller.secret.is_none());
        detected.has_runtime_config = true;
        assert!(Controller::resolve(&cfg, &detected).is_err());

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("clash-verge.yaml"), [0xff]).unwrap();
        std::fs::write(dir.path().join("config.yaml"), "external-controller: :9097").unwrap();
        assert!(Controller::resolve(&cfg, &detect_clash_verge_in(dir.path())).is_err());
    }

    #[test]
    fn detected_secret_is_bound_to_runtime_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("clash-verge.yaml"),
            "external-controller: 127.0.0.1:9097\nsecret: 'one#key'\n",
        )
        .unwrap();
        let detected = detect_clash_verge_in(dir.path());
        let mut cfg = ProxyConfig::default();
        for (addr, expected) in [
            (None, Some("one#key")),
            (Some("http://127.0.0.1:9097/"), Some("one#key")),
            (Some("127.0.0.1:9098"), None),
            (Some("https://127.0.0.1:9097"), None),
            (Some("127.0.0.1:9097/other"), None),
            (Some("http://elsewhere.invalid:9097"), None),
        ] {
            cfg.mihomo_api_url = addr.map(str::to_owned);
            assert_eq!(
                Controller::resolve(&cfg, &detected)
                    .unwrap()
                    .secret
                    .as_deref(),
                expected
            );
        }
        cfg.mihomo_secret_dpapi = Some(crate::credentials::protect("explicit").unwrap());
        assert_eq!(
            Controller::resolve(&cfg, &detected)
                .unwrap()
                .secret
                .as_deref(),
            Some("explicit")
        );
        cfg.mihomo_api_url = Some("invalid://bad".into());
        assert!(Controller::resolve(&cfg, &detected).is_err());
        assert!(local_pipe(r"\\remote\pipe\core").is_none());
    }

    #[test]
    fn runtime_pipe_uses_http_get_and_patch_without_contacting_template_endpoint() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::windows::named_pipe::ServerOptions,
        };
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let pipe = format!(r"\\.\pipe\launcher-test-{}", uuid::Uuid::new_v4());
            std::fs::write(
                dir.path().join("clash-verge.yaml"),
                format!("external-controller: ''\nexternal-controller-pipe: '{pipe}'\n"),
            )
            .unwrap();
            std::fs::write(
                dir.path().join("config.yaml"),
                "external-controller: 127.0.0.1:9097\nsecret: stale\n",
            )
            .unwrap();
            let detected = detect_clash_verge_in(dir.path());
            let c = Controller::resolve(&ProxyConfig::default(), &detected).unwrap();
            assert!(matches!(c.transport, Transport::Pipe(_)));
            assert!(detected.http.is_none() && c.secret.is_none());
            for patch in [false, true] {
                let mut server = ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(&pipe)
                    .unwrap();
                let task = tokio::spawn(async move {
                    server.connect().await.unwrap();
                    let mut request = Vec::new();
                    loop {
                        let mut chunk = [0u8; 1024];
                        let n = server.read(&mut chunk).await.unwrap();
                        assert!(n > 0 && request.len() < 8192);
                        request.extend_from_slice(&chunk[..n]);
                        if request.windows(4).any(|w| w == b"\r\n\r\n")
                            && (!patch || request.ends_with(br#"{"mode":"global"}"#))
                        {
                            break;
                        }
                    }
                    assert!(request.starts_with(if patch {
                        b"PATCH /configs HTTP/"
                    } else {
                        b"GET /configs HTTP/"
                    }));
                    server.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"mode\":\"rule\"}").await.unwrap();
                    // Keep the handle alive until the client has consumed the response.
                    let _ = server.read_u8().await;
                });
                if patch {
                    patch_mode(&c, "global").await.unwrap();
                } else {
                    assert_eq!(query_mihomo_mode(&c).await.as_deref(), Some("rule"));
                }
                tokio::time::timeout(Duration::from_secs(3), task)
                    .await
                    .unwrap()
                    .unwrap();
            }
        });
    }

    #[test]
    fn proxy_readiness_gates_commit_for_all_configured_ports() {
        let targets =
            proxy_targets("http=localhost:80;https=[::1]:443;socks=localhost:80").unwrap();
        assert_eq!(targets, [("localhost".into(), 80), ("::1".into(), 443)]);
        for bad in [
            "",
            "http://host:80",
            "host:0",
            "x:65536",
            "http=x:88;broken",
        ] {
            assert!(proxy_targets(bad).is_err());
        }
        tauri::async_runtime::block_on(async {
            let ready = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let unavailable = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let available = ("127.0.0.1".into(), ready.local_addr().unwrap().port());
            let second = ("127.0.0.1".into(), unavailable.local_addr().unwrap().port());
            drop(unavailable);
            let mut commits = 0;
            let both = [available, second.clone()];
            assert!(enable_when_ready(&both, Duration::from_millis(100), || {
                commits += 1;
                Ok(())
            })
            .await
            .is_err());
            assert_eq!(commits, 0);
            let listener = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(75)).await;
                std::net::TcpListener::bind((second.0.as_str(), second.1)).unwrap()
            });
            enable_when_ready(&both, Duration::from_secs(3), || {
                commits += 1;
                Ok(())
            })
            .await
            .unwrap();
            assert_eq!(commits, 1);
            drop(listener.await.unwrap());
        });
    }

    #[test]
    #[ignore = "read-only smoke test; requires a running local Clash Verge named pipe"]
    fn installed_clash_pipe_reports_mode_read_only() {
        let c = Controller::resolve(&ProxyConfig::default(), &detect_clash_verge()).unwrap();
        assert!(matches!(c.transport, Transport::Pipe(_)));
        let mode = tauri::async_runtime::block_on(query_mihomo_mode(&c));
        assert!(matches!(
            mode.as_deref(),
            Some("global" | "direct" | "rule")
        ));
    }
}
