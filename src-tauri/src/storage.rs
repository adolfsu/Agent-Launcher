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
    pub deferred_save: bool,
}

fn backup_corrupt(path: &Path) -> io::Result<PathBuf> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = path.with_file_name(format!("config.json.corrupt.{timestamp}.dpapi.bak"));
    write_protected_backup(&backup, &fs::read(path)?)?;
    Ok(backup)
}

fn write_protected_backup(backup: &Path, bytes: &[u8]) -> io::Result<()> {
    let encrypted = crate::credentials::transform(bytes, true)?;
    let mut temp = NamedTempFile::new_in(backup.parent().unwrap())?;
    temp.write_all(&encrypted)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(backup)?;
    Ok(())
}

fn migrate_backups(dir: &Path) -> io::Result<()> {
    for file in fs::read_dir(dir)? {
        let file = file?;
        let name = file.file_name();
        let Some(stamp) = name
            .to_str()
            .and_then(|s| s.strip_prefix("config.json.corrupt."))
            .and_then(|s| s.strip_suffix(".bak"))
            .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        else {
            continue;
        };
        if !file.file_type()?.is_file() {
            continue;
        }
        let protected = dir.join(format!("config.json.corrupt.{stamp}.dpapi.bak"));
        let raw = fs::read(file.path())?;
        if !protected.exists() {
            write_protected_backup(&protected, &raw)?;
        }
        if crate::credentials::transform(&fs::read(&protected)?, false)? == raw {
            fs::remove_file(file.path())?;
        } else {
            return Err(io::Error::other("配置备份内容不同，已保留两份文件"));
        }
    }
    Ok(())
}

fn load_at(path: &Path, defer_migration: bool) -> LoadedConfig {
    let mut loaded = LoadedConfig {
        config: LauncherConfig::default(),
        first_run: false,
        warning: None,
        backup_failed: false,
        deferred_save: false,
    };
    let err = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<LauncherConfig>(&bytes) {
            Ok(mut config) => {
                let proxy = &mut config.proxy_config;
                proxy.has_mihomo_secret = proxy.mihomo_secret_dpapi.is_some();
                if let Some(legacy) = proxy.mihomo_secret.take() {
                    let migration = crate::credentials::protect(&legacy).and_then(|encrypted| {
                        config.proxy_config.mihomo_secret_dpapi = Some(encrypted);
                        config.proxy_config.has_mihomo_secret = true;
                        if defer_migration {
                            loaded.deferred_save = true;
                            Ok(())
                        } else {
                            save_at(path, &config).map_err(|e| e.to_string())
                        }
                    });
                    if let Err(e) = migration {
                        loaded.warning =
                            Some(format!("迁移 Mihomo 密钥失败，请检查配置后重启：{e}"));
                        loaded.backup_failed = true;
                    }
                }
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

pub fn load_config_with_status(defer_migration: bool) -> LoadedConfig {
    let path = config_path();
    let mut loaded = load_at(&path, defer_migration);
    if let Some(dir) = path.parent().filter(|dir| dir.is_dir()) {
        if let Err(e) = migrate_backups(dir) {
            let warning = loaded.warning.get_or_insert_with(String::new);
            if !warning.is_empty() {
                warning.push('\n');
            }
            warning.push_str(&format!("历史备份加密失败：{e}"));
        }
    }
    loaded
}

fn save_at(path: &Path, cfg: &LauncherConfig) -> io::Result<()> {
    let mut value = serde_json::to_value(cfg)?;
    if let Some(secret) = &cfg.proxy_config.mihomo_secret_dpapi {
        value["proxy_config"]["mihomo_secret_dpapi"] = secret.clone().into();
    }
    write_json(path, &value)
}

pub(crate) fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(file.as_file_mut(), value)?;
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
        assert!(load_at(&path, false).first_run);
        let mut cfg = LauncherConfig::default();
        save_at(&path, &cfg).unwrap();
        cfg.recent_dirs.push(r"C:\Projects\项目".into());
        save_at(&path, &cfg).unwrap();
        let loaded = load_at(&path, false);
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
        let loaded = load_at(&path, false);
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
        assert_eq!(
            crate::credentials::transform(&fs::read(backup).unwrap(), false).unwrap(),
            b"{broken"
        );
    }

    #[test]
    fn unreadable_config_with_failed_backup_stays_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::create_dir(&path).unwrap();
        let loaded = load_at(&path, false);
        assert!(!loaded.first_run && loaded.backup_failed);
        assert!(loaded.warning.unwrap().contains(path.to_str().unwrap()));
        assert!(path.is_dir());
    }

    #[test]
    fn legacy_secret_migrates_atomically_and_ipc_only_reports_presence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut data = serde_json::to_value(LauncherConfig::default()).unwrap();
        data["proxy_config"]["mihomo_secret"] = "test-credential".into();
        write_json(&path, &data).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(load_at(&path, true).deferred_save);
        assert_eq!(fs::read(&path).unwrap(), before);
        let result = load_at(&path, false);
        assert!(result.warning.is_none());
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("test-credential") && disk.contains("mihomo_secret_dpapi"));
        let public = serde_json::to_value(&result.config).unwrap();
        assert_eq!(public["proxy_config"]["has_mihomo_secret"], true);
        assert!(public["proxy_config"].get("mihomo_secret_dpapi").is_none());
        assert!(public["proxy_config"].get("mihomo_secret").is_none());
        let config = load_at(&path, false).config.proxy_config;
        let mut draft = config.clone();
        assert_eq!(
            crate::edited_proxy_config(draft.clone(), &config)
                .unwrap()
                .mihomo_secret_dpapi,
            config.mihomo_secret_dpapi
        );
        draft.mihomo_secret = Some(String::new());
        assert!(
            !crate::edited_proxy_config(draft, &config)
                .unwrap()
                .has_mihomo_secret
        );
        assert_eq!(
            crate::credentials::unprotect(config.mihomo_secret_dpapi.as_ref().unwrap()).unwrap(),
            "test-credential"
        );
    }
}
