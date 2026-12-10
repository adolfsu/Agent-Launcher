mod discovery;
pub mod injector;
pub mod models;
mod paths;
pub mod scanner;
pub mod translations;

use std::sync::{Mutex, MutexGuard};

// A batch and a concurrent scan should observe complete installations.
fn catalog_lock() -> Result<MutexGuard<'static, ()>, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().map_err(|_| "技能库操作被中断".to_owned())
}

pub fn open_skill_folder(skill_id: &str, source_path: Option<&str>) -> Result<(), String> {
    paths::validate_id(skill_id)?;
    let layout = paths::Layout::for_user()?;
    let _guard = catalog_lock()?;
    let path = discovery::discover(&layout, false)?
        .into_iter()
        .find(|skill| {
            skill.id.to_lowercase() == skill_id.to_lowercase()
                && source_path.is_none_or(|requested| {
                    dunce::simplified(&skill.path) == std::path::Path::new(requested)
                })
        })
        .map(|skill| skill.path)
        .ok_or("未找到该技能源，请刷新技能库")?;
    crate::process::open_in_explorer(&dunce::simplified(&path).to_string_lossy())
}

pub fn open_central_skills_folder() -> Result<(), String> {
    let layout = paths::Layout::for_user()?;
    let dir = &layout.central[0]; // %USERPROFILE%\.agents\skills
    if !dir.exists() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::process::open_in_explorer(&dunce::simplified(dir).to_string_lossy())
}

#[cfg(test)]
mod tests;
