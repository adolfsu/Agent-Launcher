use super::{
    paths::{regular_file, validate_id, Layout, Target},
    scanner::parse_at,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

type Owner = (&'static str, &'static str);

pub(super) fn source_key(text: &str) -> String {
    text.trim().replace("\r\n", "\n").replace('\r', "\n")
}

pub(super) struct DiscoveredSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub path: PathBuf,
    pub owner: Option<Owner>,
}

fn read_skill(
    dir: &Path,
    id: &str,
    owner: Option<Owner>,
    central_roots: &[PathBuf],
) -> Option<DiscoveredSkill> {
    if validate_id(id).is_err() || !regular_file(&dir.join("SKILL.md")) {
        return None;
    }
    let path = fs::canonicalize(dir).ok()?;
    if !central_roots.is_empty()
        && !central_roots
            .iter()
            .any(|root| path.parent() == Some(root.as_path()))
    {
        return None;
    }
    let (name, description, tags) = parse_at(&path, id)?;
    Some(DiscoveredSkill {
        id: id.into(),
        name,
        description,
        tags,
        path,
        owner,
    })
}

fn read_library(
    dir: &Path,
    owner: Option<Owner>,
    central_roots: &[PathBuf],
) -> io::Result<Vec<DiscoveredSkill>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(vec![])
        }
        Err(e) => return Err(e),
    };
    let mut skills = Vec::new();
    for entry in entries {
        let entry = entry?;
        if let Some(skill) = entry
            .file_name()
            .to_str()
            .and_then(|id| read_skill(&entry.path(), id, owner, central_roots))
        {
            skills.push(skill);
        }
    }
    skills.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(skills)
}

#[derive(Deserialize)]
struct InstalledPlugins {
    plugins: BTreeMap<String, serde_json::Value>,
}

// WorkBuddy records the installed version of each plugin. Other versions and the
// marketplace checkout may contain the same manifests, plus uninstalled products.
fn plugin_skills(target: &Target) -> io::Result<Vec<DiscoveredSkill>> {
    let manifest = target
        .dir
        .with_file_name("plugins")
        .join("installed_plugins.json");
    let file = match fs::File::open(&manifest) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let registry: InstalledPlugins = serde_json::from_reader(file)?;
    let owner = Some((target.id, target.name));
    let mut skills = Vec::new();
    for (plugin, records) in registry.plugins {
        let Some(records) = records.as_array() else {
            continue;
        };
        for record in records {
            if record["scope"].as_str() != Some("user") {
                continue;
            }
            let Some(dir) = record["installPath"]
                .as_str()
                .map(Path::new)
                .filter(|p| p.is_absolute())
            else {
                continue;
            };
            // A single-skill plugin puts SKILL.md in its version directory. The
            // manifest name identifies the skill, whereas the folder names the release.
            let fallback = plugin.split('@').next().unwrap_or(&plugin);
            if let Some(mut skill) = read_skill(dir, fallback, owner, &[]) {
                if validate_id(&skill.name).is_ok() {
                    skill.id = skill.name.clone();
                }
                skills.push(skill);
            }
            let nested = dir.join("skills");
            match read_library(&nested, owner, &[]) {
                Ok(entries) => skills.extend(entries),
                Err(e) => log::warn!("读取插件技能目录 {} 失败：{e}", nested.display()),
            }
        }
    }
    Ok(skills)
}

pub(super) fn discover(
    layout: &Layout,
    central_only: bool,
) -> Result<Vec<DiscoveredSkill>, String> {
    let mut skills = Vec::new();
    let mut central_ids = HashSet::new();
    for root in &layout.central {
        for skill in read_library(root, None, &layout.central)
            .map_err(|e| format!("读取技能目录 {} 失败：{e}", root.display()))?
        {
            if central_ids.insert(skill.id.to_lowercase()) {
                skills.push(skill);
            }
        }
    }
    if central_only {
        return Ok(skills);
    }
    for target in &layout.targets {
        let owner = Some((target.id, target.name));
        for dir in [&target.dir, &target.dir.join(".system")] {
            skills.extend(
                read_library(dir, owner, &[])
                    .map_err(|e| format!("读取技能目录 {} 失败：{e}", dir.display()))?,
            );
        }
    }
    for target in &layout.source_dirs {
        match read_library(&target.dir, Some((target.id, target.name)), &[]) {
            Ok(entries) => skills.extend(entries),
            Err(e) => log::warn!("读取 {} 技能目录失败：{e}", target.dir.display()),
        }
        if matches!(target.id, "workbuddy" | "workbuddy-ai") {
            match plugin_skills(target) {
                Ok(entries) => skills.extend(entries),
                Err(e) => log::warn!("读取 {} 已安装插件清单失败：{e}", target.name),
            }
        }
    }
    Ok(skills)
}
