use super::{
    catalog_lock,
    models::{SkillAgentTarget, SkillItem, SkillMountStatus, SkillSource},
    paths::{is_junction, is_reparse, pin_entry, regular_file, target_id, Layout},
};
use crate::{models::LauncherConfig, registry, storage};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;
use yaml_serde::Value;

fn frontmatter(file: fs::File) -> Option<Value> {
    // Only read the header. A large Markdown body or an unclosed fence has bounded cost.
    let mut lines = BufReader::new(file.take(64 * 1024)).lines();
    let first = lines.next()?.ok()?;
    if first.trim_start_matches('\u{feff}').trim_end() != "---" {
        return None;
    }
    let mut yaml = String::new();
    for line in lines {
        let line = line.ok()?;
        if matches!(line.trim_end(), "---" | "...") {
            return yaml_serde::from_str(&yaml).ok();
        }
        yaml.push_str(&line);
        yaml.push('\n');
    }
    None
}

pub fn parse_skill_md(dir_path: &Path) -> Option<(String, String, Vec<String>)> {
    parse_at(dir_path, &dir_path.file_name()?.to_string_lossy())
}

pub(super) fn parse_at(dir: &Path, folder_name: &str) -> Option<(String, String, Vec<String>)> {
    let file = pin_entry(&dir.join("SKILL.md"), FILE_GENERIC_READ).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || is_reparse(&meta) {
        return None;
    }
    let header = frontmatter(file).unwrap_or_default();
    let text = |v: &Value| {
        v.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let name = text(&header["name"]).unwrap_or_else(|| folder_name.to_owned());
    let description = text(&header["description"]).unwrap_or_default();
    let tags = match &header["tags"] {
        Value::Sequence(items) => items.iter().filter_map(text).collect(),
        value => text(value).into_iter().collect(),
    };
    Some((name, description, tags))
}

pub(super) fn detected_agents() -> Result<HashSet<String>, String> {
    // Read the configured discovery paths without running config migrations on a scan.
    let cfg: LauncherConfig = match fs::File::open(storage::config_path()) {
        Ok(file) => {
            serde_json::from_reader(file).map_err(|e| format!("读取 Agent 配置失败：{e}"))?
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => LauncherConfig::default(),
        Err(e) => return Err(format!("读取 Agent 配置失败：{e}")),
    };
    let report = crate::scanner::scan_agents(&cfg.scan_dirs, &cfg.agents)?;
    let discovered = report.candidates.into_iter().filter_map(|c| c.signature_id);
    // Also include still-installed registered executables outside the discovery directories.
    let configured = cfg.agents.into_iter().filter_map(|mut a| {
        registry::repair_identity(&mut a);
        a.signature_id
            .filter(|_| Path::new(&a.executable_path).is_file())
    });
    Ok(discovered
        .chain(configured)
        .map(|id| target_id(&id).to_owned())
        .collect())
}

fn mount_status(path: &Path, source: &Path, central: bool) -> SkillMountStatus {
    let check_path = if regular_file(&path.join("SKILL.md")) {
        Some(path.to_path_buf())
    } else if regular_file(
        &path
            .parent()
            .unwrap_or(path)
            .join(".system")
            .join(path.file_name().unwrap_or_default())
            .join("SKILL.md"),
    ) {
        Some(
            path.parent()
                .unwrap_or(path)
                .join(".system")
                .join(path.file_name().unwrap_or_default()),
        )
    } else {
        None
    };

    let Some(effective_path) = check_path else {
        return SkillMountStatus::NotInstalled;
    };

    match fs::symlink_metadata(&effective_path) {
        Ok(m) if !is_reparse(&m) && m.is_dir() => SkillMountStatus::Copied,
        Ok(m)
            if is_reparse(&m)
                && pin_entry(&effective_path, 0)
                    .and_then(|f| is_junction(&f))
                    .unwrap_or(false)
                && (!central || fs::canonicalize(&effective_path).is_ok_and(|p| p == source)) =>
        {
            SkillMountStatus::LinkedJunction
        }
        _ => SkillMountStatus::NotInstalled,
    }
}

pub(super) use super::discovery::discover;

pub(super) fn scan_in(
    layout: &Layout,
    detected: &HashSet<String>,
) -> Result<Vec<SkillItem>, String> {
    let mut groups = BTreeMap::new();
    for skill in discover(layout, false)? {
        let key = (
            skill.id.to_lowercase(),
            super::discovery::source_key(&skill.description),
        );
        let origin = skill.owner.map(|(id, name)| SkillSource {
            agent_signature_id: id.into(),
            agent_name: name.into(),
            path: dunce::simplified(&skill.path)
                .to_string_lossy()
                .into_owned(),
        });
        let (_, sources) = groups
            .entry(key)
            .or_insert_with(|| (skill, Vec::<SkillSource>::new()));
        if let Some(origin) = origin {
            if !sources
                .iter()
                .any(|s| s.agent_signature_id == origin.agent_signature_id)
            {
                sources.push(origin);
            }
        }
    }
    let mut items = Vec::with_capacity(groups.len());
    for (skill, sources) in groups.into_values() {
        let is_central = skill.owner.is_none();
        let targets = layout
            .targets
            .iter()
            .map(|t| {
                let dest = t.dir.join(&skill.id);
                SkillAgentTarget {
                    agent_signature_id: t.id.into(),
                    agent_name: t.name.into(),
                    target_dir: dunce::simplified(&dest).to_string_lossy().into_owned(),
                    is_agent_detected: detected.contains(t.id),
                    mount_status: if sources.iter().any(|s| s.agent_signature_id == t.id) {
                        mount_status(&dest, &skill.path, is_central)
                    } else {
                        SkillMountStatus::NotInstalled
                    },
                }
            })
            .collect();
        items.push(SkillItem {
            id: skill.id,
            name: skill.name,
            description: skill.description,
            tags: skill.tags,
            sources,
            path: dunce::simplified(&skill.path)
                .to_string_lossy()
                .into_owned(),
            is_central,
            targets,
        });
    }
    Ok(items)
}

pub fn scan_skills() -> Result<Vec<SkillItem>, String> {
    let detected = detected_agents()?;
    let _guard = catalog_lock()?;
    scan_in(&Layout::for_user()?, &detected)
}
