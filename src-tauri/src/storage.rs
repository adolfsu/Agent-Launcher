use crate::models::LauncherConfig;
use std::fs;
use std::path::PathBuf;

pub fn config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("AgentLauncher").join("config.json")
}

pub fn config_exists() -> bool {
    config_path().exists()
}

pub fn load_config() -> LauncherConfig {
    let path = config_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<LauncherConfig>(&content) {
            return cfg;
        }
    }
    LauncherConfig::default()
}

pub fn save_config(cfg: &LauncherConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {}", e))?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("保存配置失败: {}", e))?;
    Ok(())
}
