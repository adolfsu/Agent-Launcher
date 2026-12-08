use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Desktop,
    Cli,
    Service,
    Router,
    Vpn,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    Executable,
    Appx,
    CliTerminal,
    Command,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentEntry {
    pub id: String,
    pub name: String,
    pub signature_id: Option<String>,
    pub kind: AgentKind,
    pub launch_mode: LaunchMode,
    pub executable_path: String,
    pub args: String,
    pub working_dir: Option<String>,
    pub process_names: Vec<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub is_auto_detected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ActivityState {
    #[default]
    Idle,
    Busy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatus {
    pub id: String,
    pub running: bool,
    pub pids: Vec<u32>,
    #[serde(skip)]
    pub console_owners: Vec<u32>,
    pub instance_count: usize,
    pub memory_mb: u64,
    pub window_state: WindowState,
    #[serde(default)]
    pub activity: ActivityState,
    #[serde(default)]
    pub cpu_percent: f32,
    #[serde(default)]
    pub io_kbps: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowState {
    Visible,
    Hidden,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanCandidate {
    pub signature_id: Option<String>,
    pub name: String,
    pub kind: AgentKind,
    pub launch_mode: LaunchMode,
    pub executable_path: String,
    pub args: String,
    pub working_dir: Option<String>,
    pub process_names: Vec<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub source: String,
    pub already_added: bool,
}

pub fn default_toggle_shortcut() -> Option<String> {
    Some("Alt+Shift+A".to_string())
}

pub fn default_hide_shortcut() -> Option<String> {
    Some("Ctrl+Alt+H".into())
}

fn auto_check_default() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub agent_ids: Vec<String>,
}

pub fn default_proxy_server() -> String {
    "127.0.0.1:7897".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProxyConfig {
    #[serde(default)]
    pub vpn_agent_id: Option<String>,
    #[serde(default = "default_proxy_server")]
    pub proxy_server: String,
    #[serde(default)]
    pub mihomo_api_url: Option<String>,
    #[serde(default, skip_serializing)]
    pub mihomo_secret: Option<String>,
    #[serde(default, skip_serializing)]
    pub mihomo_secret_dpapi: Option<String>,
    #[serde(default)]
    pub has_mihomo_secret: bool,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            vpn_agent_id: None,
            proxy_server: default_proxy_server(),
            mihomo_api_url: None,
            mihomo_secret: None,
            mihomo_secret_dpapi: None,
            has_mihomo_secret: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub enabled: bool,
    pub server: String,
    pub vpn_running: bool,
    pub vpn_agent_id: Option<String>,
    pub vpn_agent_name: Option<String>,
    pub mihomo_reachable: bool,
    pub mihomo_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherConfig {
    #[serde(default)]
    pub scan_pending: bool,
    #[serde(default)]
    pub revision: u64,
    pub agents: Vec<AgentEntry>,
    pub scan_dirs: Vec<String>,
    pub recent_dirs: Vec<String>,
    #[serde(default = "default_toggle_shortcut")]
    pub toggle_shortcut: Option<String>,
    #[serde(default = "default_hide_shortcut")]
    pub hide_shortcut: Option<String>,
    #[serde(default = "auto_check_default")]
    pub auto_check_update: bool,
    #[serde(default)]
    pub skipped_version: Option<String>,
    #[serde(default)]
    pub folders: Vec<AgentFolder>,
    #[serde(default)]
    pub proxy_config: ProxyConfig,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        let mut default_dirs = vec![
            "C:\\Program Files".to_string(),
            "C:\\Program Files (x86)".to_string(),
        ];
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            default_dirs.push(format!("{}\\Programs", local_app));
        }
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".to_string());
        Self {
            revision: 0,
            scan_pending: false,
            agents: Vec::new(),
            scan_dirs: default_dirs,
            recent_dirs: vec![user_profile],
            toggle_shortcut: default_toggle_shortcut(),
            hide_shortcut: default_hide_shortcut(),
            auto_check_update: true,
            skipped_version: None,
            folders: Vec::new(),
            proxy_config: ProxyConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_settings_are_read_without_update_fields() {
        let cfg: LauncherConfig = serde_json::from_str(
            r#"{"agents":[],"scan_dirs":["E:\\Tools"],"recent_dirs":[],"hide_shortcut":null}"#,
        )
        .unwrap();
        assert!(cfg.auto_check_update);
        assert_eq!(cfg.skipped_version, None);
        assert_eq!(cfg.hide_shortcut, None);
        assert_eq!(cfg.scan_dirs, [r"E:\Tools"]);
        assert!(cfg.folders.is_empty());
        assert_eq!(cfg.proxy_config.proxy_server, "127.0.0.1:7897");
    }
}
