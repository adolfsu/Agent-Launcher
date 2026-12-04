use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Desktop,
    Cli,
    Service,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatus {
    pub id: String,
    pub running: bool,
    pub pids: Vec<u32>,
    pub instance_count: usize,
    pub memory_mb: u64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub agents: Vec<AgentEntry>,
    pub scan_dirs: Vec<String>,
    pub recent_dirs: Vec<String>,
    #[serde(default = "default_toggle_shortcut")]
    pub toggle_shortcut: Option<String>,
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
            agents: Vec::new(),
            scan_dirs: default_dirs,
            recent_dirs: vec![user_profile],
            toggle_shortcut: default_toggle_shortcut(),
        }
    }
}
