use crate::models::LauncherConfig;
use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

pub fn config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("AgentLauncher").join("config.json")
}

pub struct LoadedConfig {
    pub config: LauncherConfig,
    pub first_run: bool,
    pub warning: Option<String>,
    pub backup_failed: bool,
}

fn backup_corrupt(path: &Path) -> io::Result<PathBuf> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = path.with_file_name(format!("config.json.corrupt.{timestamp}.bak"));
    let mut source = fs::File::open(path)?;
    let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
    io::copy(&mut source, temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(&backup)?;
    Ok(backup)
}

fn load_at(path: &Path) -> LoadedConfig {
    let mut loaded = LoadedConfig {
        config: LauncherConfig::default(),
        first_run: false,
        warning: None,
        backup_failed: false,
    };
    let err = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(config) => {
                loaded.config = config;
                return loaded;
            }
            Err(e) => e.to_string(),
        },
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                && fs::symlink_metadata(path)
                    .is_err_and(|m| m.kind() == io::ErrorKind::NotFound) =>
        {
            loaded.first_run = true;
            return loaded;
        }
        Err(e) => e.to_string(),
    };
    loaded.warning = Some(match backup_corrupt(path) {
        Ok(backup) => format!(
            "配置读取失败（{err}），已保留原文件并备份到 {}。请检查并恢复配置。",
            backup.display()
        ),
        Err(e) => {
            loaded.backup_failed = true;
            format!("配置读取失败（{err}），备份也失败（{e}）。原文件 {} 未改动。请检查并恢复配置后重启；本次不会覆盖该文件。", path.display())
        }
    });
    loaded
}

pub fn load_config_with_status() -> LoadedConfig {
    load_at(&config_path())
}

fn save_at(path: &Path, cfg: &LauncherConfig) -> io::Result<()> {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(file.as_file_mut(), cfg)?;
    file.flush()?;
    file.as_file().sync_all()?;
    let temp = file.into_temp_path();
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe {
        MoveFileExW(
            wide(&temp).as_ptr(),
            wide(path).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn save_config(cfg: &LauncherConfig) -> Result<(), String> {
    save_at(&config_path(), cfg).map_err(|e| format!("保存配置失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    #[test]
    fn atomic_save_replaces_complete_config_without_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        assert!(load_at(&path).first_run);
        let mut cfg = LauncherConfig::default();
        save_at(&path, &cfg).unwrap();
        cfg.recent_dirs.push(r"C:\Projects\项目".into());
        save_at(&path, &cfg).unwrap();
        let loaded = load_at(&path);
        assert!(!loaded.first_run && loaded.warning.is_none());
        assert_eq!(
            serde_json::to_value(loaded.config).unwrap(),
            serde_json::to_value(cfg).unwrap()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_replace_leaves_original_and_cleans_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, b"original").unwrap();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        assert!(save_at(&path, &LauncherConfig::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_json_is_backed_up_and_never_treated_as_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, b"{broken").unwrap();
        let loaded = load_at(&path);
        assert!(!loaded.first_run && !loaded.backup_failed && loaded.config.agents.is_empty());
        let backup = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("config.json.corrupt.")
            })
            .unwrap();
        assert_eq!(backup.extension().unwrap(), "bak");
        assert!(loaded.warning.unwrap().contains(backup.to_str().unwrap()));
        assert_eq!(fs::read(path).unwrap(), b"{broken");
        assert_eq!(fs::read(backup).unwrap(), b"{broken");
    }

    #[test]
    fn unreadable_config_with_failed_backup_stays_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::create_dir(&path).unwrap();
        let loaded = load_at(&path);
        assert!(!loaded.first_run && loaded.backup_failed);
        assert!(loaded.warning.unwrap().contains(path.to_str().unwrap()));
        assert!(path.is_dir());
    }
}
