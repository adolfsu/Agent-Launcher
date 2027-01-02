use crate::{models::AgentEntry, process};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
mod catalog;
mod identify;
mod preferences;
pub mod removal;
pub use catalog::*;
use identify::merge;
pub use preferences::*;
use std::os::windows::fs::MetadataExt;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareItem {
    pub args: String,
    pub component: bool,
    pub aliases: Vec<String>,
    pub pref_id: String,
    pub family: Option<String>,
    pub old_versions: Vec<String>,
    pub uninstall_links: Vec<String>,
    pub recognized: bool,
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub path: String,
    pub source: String,
    pub category: String,
    pub agent_id: Option<String>,
    pub is_agent: bool,
    pub missing: bool,
    pub needs_confirmation: bool,
    pub candidate_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareCatalog {
    pub items: Vec<SoftwareItem>,
    pub filtered: usize,
    pub merged: usize,
    pub warnings: Vec<String>,
    pub scanned_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct RawSoftwareItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<PathBuf>,
    #[serde(default)]
    args: String,
    name: String,
    path: String,
    publisher: Option<String>,
    version: Option<String>,
    source: String,
}

fn display(path: &Path) -> String {
    path.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_owned()
}
fn unsafe_entry(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
}
fn local(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let plain = display(path);
    let Some(prefix) = plain.get(..3).filter(|p| p.ends_with(":\\")) else {
        return false;
    };
    let drive: Vec<_> = std::ffi::OsStr::new(prefix)
        .encode_wide()
        .chain(Some(0))
        .collect();
    matches!(
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) },
        2 | 3 | 6
    )
}

fn modified_at(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|value| value.as_secs())
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn software_id(path: &str, name: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_ascii_lowercase().hash(&mut hasher);
    name.hash(&mut hasher);
    format!("software-{:016x}", hasher.finish())
}

fn candidate_paths(agent: &AgentEntry) -> Vec<String> {
    let mut paths = find_candidates(&agent.executable_path);
    if let Some(path) = process::installed_codex_cli(agent) {
        let candidate = display(&path);
        if !paths.iter().any(|p| p.eq_ignore_ascii_case(&candidate)) {
            paths.insert(0, candidate);
            paths.truncate(8)
        }
    }
    paths
}
fn app_path(file_name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let key: Vec<u16> = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file_name}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buffer = [0u16; 2048];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let result = unsafe {
            RegGetValueW(
                hive,
                key.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if result == 0 && bytes > 2 {
            let value = String::from_utf16_lossy(&buffer[..bytes as usize / 2 - 1]);
            let p = Path::new(value.trim_matches('"'));
            if local(p)
                && p.is_file()
                && p.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(file_name))
            {
                return Some(display(p));
            }
        }
    }
    None
}
fn find_candidates(input: &str) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(400);
    let target = Path::new(input);
    let Some(file_name) = target.file_name().and_then(|v| v.to_str()) else {
        return vec![];
    };
    let mut candidates = Vec::new();
    if let Some(value) = app_path(file_name) {
        candidates.push(value)
    }
    if let Some(parent) = target
        .parent()
        .and_then(Path::parent)
        .filter(|p| p.parent().is_some() && local(p))
    {
        if let Ok(read) = fs::read_dir(parent) {
            for item in read.flatten().take(64) {
                if std::time::Instant::now() >= deadline {
                    break;
                }
                let path = item.path().join(file_name);
                if path.is_file()
                    && path
                        .file_name()
                        .is_some_and(|v| v.eq_ignore_ascii_case(file_name))
                {
                    candidates.push(path.to_string_lossy().into_owned());
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path)
            .filter(|p| p.is_absolute() && local(p))
            .take(48)
        {
            if std::time::Instant::now() >= deadline {
                break;
            }
            let candidate = dir.join(file_name);
            if candidate.is_file() {
                candidates.push(candidate.to_string_lossy().into_owned());
            }
        }
    }
    candidates.retain(|p| !p.eq_ignore_ascii_case(input));
    candidates.sort_by_key(|value| value.to_ascii_lowercase());
    candidates.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    candidates.truncate(8);
    candidates
}

pub fn agent_path_candidates(agent: &AgentEntry) -> Vec<String> {
    candidate_paths(agent)
}

fn run_software_discovery() -> Result<(Vec<RawSoftwareItem>, Vec<String>), String> {
    discover_sources(&[])
}

fn discover_sources(changes: &[PathBuf]) -> Result<(Vec<RawSoftwareItem>, Vec<String>), String> {
    let script = include_str!("workspace/discover.ps1");
    let links = if changes.is_empty() {
        String::new()
    } else {
        serde_json::to_string(changes).map_err(|e| e.to_string())?
    };
    let output = Command::new("powershell.exe")
        .env("NOVA_LINKS", links)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法运行软件发现：{e}"))?;
    if !output.status.success() {
        return Err(format!(
            "软件发现失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    #[derive(Deserialize)]
    struct Discovery {
        items: Vec<RawSoftwareItem>,
        warnings: Vec<String>,
    }
    let result: Discovery =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("软件发现结果格式无效：{e}"))?;
    Ok((result.items, result.warnings))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
