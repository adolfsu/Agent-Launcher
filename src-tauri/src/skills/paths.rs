use crate::registry::builtin_signatures;
use std::{
    env, fs, io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

pub(super) struct Target {
    pub id: &'static str,
    pub name: &'static str,
    pub dir: PathBuf,
}

pub(super) struct Layout {
    pub central: [PathBuf; 2],
    pub targets: Vec<Target>,
    // Vendor libraries are discovery sources. Only `targets` are launcher-managed destinations.
    pub source_dirs: Vec<Target>,
    profile: PathBuf,
}

pub(super) fn target_id(id: &str) -> &str {
    match id {
        "codex" | "codex-desktop" => "codex-cli",
        _ => id,
    }
}

pub(super) fn validate_id(id: &str) -> Result<(), String> {
    // Win32 also interprets device names with extensions and superscript digits.
    let stem = id
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']) || matches!(n, "¹" | "²" | "³"));
    if id.is_empty()
        || id.encode_utf16().nth(255).is_some()
        || id.ends_with(['.', ' '])
        || device
        || id.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || id.bytes().any(|c| c < 32)
    {
        return Err(format!("无效的技能文件夹名称：{id:?}"));
    }
    Ok(())
}

pub(super) fn is_reparse(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub(super) fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !is_reparse(&m))
}

// Pin the entry itself (including against rename) without following its final component.
pub(super) fn pin_entry(path: &Path, extra_access: u32) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | extra_access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

pub(super) fn is_junction(entry: &fs::File) -> io::Result<bool> {
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // Query the reparse tag on the open entry, including when its target is gone.
    if unsafe {
        GetFileInformationByHandleEx(
            entry.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(info.ReparseTag == IO_REPARSE_TAG_MOUNT_POINT)
}

pub(super) fn pin_directory(path: &Path) -> io::Result<fs::File> {
    let file = pin_entry(path, 0)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || is_reparse(&meta) {
        return Err(io::Error::other(format!(
            "需要普通目录：{}",
            path.display()
        )));
    }
    Ok(file)
}

impl Layout {
    pub fn for_user() -> Result<Self, String> {
        let base = |key| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| format!("无法确定 {key} 的绝对路径"))
        };
        let mut layout =
            Self::new(&base("USERPROFILE")?, &base("APPDATA")?).map_err(|e| e.to_string())?;
        for source in &mut layout.source_dirs {
            let variable = match source.id {
                "workbuddy" => "WORKBUDDY_CONFIG_DIR",
                "deepseek-harness" => "DSH_HOME",
                "codebuddy" => "CODEBUDDY_CONFIG_DIR",
                _ => continue,
            };
            if let Some(home) = env::var_os(variable)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                source.dir = home.join("skills");
            }
        }
        Ok(layout)
    }

    pub fn new(profile: &Path, appdata: &Path) -> io::Result<Self> {
        // Keep verbatim absolute paths internally, even when a child pushes a path past MAX_PATH.
        let profile = fs::canonicalize(profile)?;
        let local = fs::canonicalize(appdata)?.join(r"AgentLauncher\skills");
        let mut central = [profile.join(r".agents\skills"), local];
        for root in &mut central {
            match fs::canonicalize(&*root) {
                Ok(path) => *root = path,
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        let signatures = builtin_signatures();
        let targets = [
            ("codex-cli", r".codex\skills"),
            ("claude-code", r".claude\skills"),
            ("antigravity-desktop", r".gemini\antigravity\skills"),
            ("antigravity-cli", r".gemini\antigravity-cli\skills"),
            ("cursor", r".cursor\skills"),
            ("windsurf", r".codeium\windsurf\skills"),
        ]
        .into_iter()
        .map(|(id, relative)| {
            let sig = signatures
                .iter()
                .find(|s| s.id == id)
                .expect("built-in skill target");
            Target {
                id,
                name: if id == "codex-cli" { "Codex" } else { sig.name },
                dir: profile.join(relative),
            }
        })
        .collect();
        let source_dirs = [
            ("workbuddy", "WorkBuddy", r".workbuddy\skills"),
            ("workbuddy-ai", "WorkBuddy AI", r".workbuddy-ai\skills"),
            ("deepseek-harness", "DeepSeek Harness", r".dsh\skills"),
            ("codebuddy", "CodeBuddy", r".codebuddy\skills"),
        ]
        .into_iter()
        .map(|(id, name, relative)| Target {
            id,
            name,
            dir: profile.join(relative),
        })
        .collect();
        Ok(Self {
            central,
            targets,
            source_dirs,
            profile,
        })
    }

    pub fn roots(&self, central_only: bool) -> impl Iterator<Item = (&Path, bool)> {
        self.central.iter().map(|p| (p.as_path(), true)).chain(
            self.targets
                .iter()
                .filter(move |_| !central_only)
                .map(|t| (t.dir.as_path(), false)),
        )
    }

    pub fn skill_path(&self, root: &Path, id: &str, central: bool) -> Option<PathBuf> {
        let direct = root.join(id);
        if let Ok(path) = fs::canonicalize(&direct) {
            if !central
                || self
                    .central
                    .iter()
                    .any(|r| path.parent() == Some(r.as_path()))
            {
                if regular_file(&path.join("SKILL.md")) {
                    return Some(path);
                }
            }
        }
        // If not directly at root/<id>, also check known category subfolders (e.g. .system/<id>)
        if !central {
            let sub = root.join(".system").join(id);
            if let Ok(path) = fs::canonicalize(&sub) {
                if regular_file(&path.join("SKILL.md")) {
                    return Some(path);
                }
            }
        }
        None
    }

    pub fn find_skill(&self, id: &str, central_only: bool) -> Option<PathBuf> {
        self.roots(central_only)
            .find_map(|(root, central)| self.skill_path(root, id, central))
    }

    // Walk from the trusted profile one component at a time. Keep every parent open
    // throughout a mutation so a redirected agent directory cannot lead into a library.
    pub fn pin_target_root(&self, target: &Target, create: bool) -> io::Result<Vec<fs::File>> {
        let contains = |a: &Path, b: &Path| {
            b.ancestors()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(a.as_os_str()))
        };
        if self
            .central
            .iter()
            .any(|r| contains(r, &target.dir) || contains(&target.dir, r))
        {
            return Err(io::Error::other("Agent 技能目录与中央库重叠"));
        }
        let mut path = self.profile.clone();
        let mut handles = vec![pin_directory(&path)?];
        for part in target
            .dir
            .strip_prefix(&self.profile)
            .expect("built-in target under profile")
        {
            path.push(part);
            let handle = match pin_directory(&path) {
                Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                    match fs::create_dir(&path) {
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                        result => result?,
                    }
                    pin_directory(&path)?
                }
                result => result?,
            };
            handles.push(handle);
        }
        Ok(handles)
    }
}
