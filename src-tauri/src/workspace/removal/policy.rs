use super::*;
use identify::{has, leaf, root, runtime, uninstaller, version};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Registration {
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub icon: String,
    pub install: String,
    pub cmd: String,
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Official {
    pub exe: String,
    pub args: Vec<String>,
    pub msi: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Plan {
    pub kind: String,
    pub dir: String,
    pub exe: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub agent: Option<String>,
    pub reg: Option<Registration>,
    pub official: Option<Official>,
    pub exclusive: bool,
    pub private_data: bool,
    pub stamp: Option<(u64, u64)>,
    pub installer_stamp: Option<(u64, u64)>,
}

pub(super) fn stamp(path: &str) -> Option<(u64, u64)> {
    let m = fs::symlink_metadata(path).ok()?;
    (!unsafe_entry(&m)).then(|| (m.creation_time(), m.last_write_time()))
}

fn name_id(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

fn product_matches(name: &str, reg: &Registration) -> bool {
    let bare = reg.name.split(" (").next().unwrap_or_default();
    !name.is_empty() && (name_id(name) == name_id(bare) || name_id(name) == name_id(&reg.name))
}

pub(super) fn plain_local(s: &str) -> bool {
    let p = Path::new(s);
    let Some(prefix) = s.get(..3) else {
        return false;
    };
    prefix.as_bytes()[0].is_ascii_alphabetic()
        && prefix.ends_with(":\\")
        && !s[3..].contains(['/', ':', '"', '*', '?', '<', '>', '|'])
        && !s.chars().any(char::is_control)
        && s[3..]
            .split('\\')
            .all(|v| !v.is_empty() && !v.ends_with(['.', ' ']))
        && local(p)
        && p.ancestors().all(|path| match path.symlink_metadata() {
            Ok(m) => !unsafe_entry(&m),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        })
}

fn protected(dir: &str) -> bool {
    let path = dir.to_lowercase();
    let p = Path::new(&path);
    let base = leaf(&path);
    !plain_local(dir)
        || p.components().count() < 3
        || runtime(&path)
        || [
            "windows",
            "users",
            "program files",
            "program files (x86)",
            "programdata",
            "appdata",
            "local",
            "roaming",
            "desktop",
            "downloads",
            "documents",
            "pictures",
            "music",
            "videos",
            "programs",
            "temp",
            "apps",
            "software",
            "bin",
            "common files",
            "microsoft",
            "public",
            "system32",
            "agentlauncher",
            "shared",
            "data",
            "tools",
            "games",
            "onedrive",
            "backup",
        ]
        .contains(&base.as_str())
        || has(
            &format!("{path}\\"),
            &[
                r"\windows\",
                r"\common files\",
                r"\windowsapps\",
                r"\systemapps\",
                r"\driverstore\",
                r"\package cache\",
                r"\microsoft\windows\",
                r"\$recycle.bin\",
                r"\agentlauncher\",
            ],
        )
        || [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramData",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "TEMP",
            "PUBLIC",
        ]
        .iter()
        .filter_map(std::env::var_os)
        .any(|s| PathBuf::from(s).to_string_lossy().to_lowercase() == path)
        || std::env::current_exe().is_ok_and(|s| inside(&display(&s), dir))
}

pub(super) fn inside(path: &str, dir: &str) -> bool {
    !dir.is_empty()
        && path
            .to_lowercase()
            .starts_with(&format!("{}\\", dir.trim_end_matches('\\').to_lowercase()))
}

fn command(raw: &str, reg: &Registration, main: &str, dir: &str) -> Option<Official> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return None;
    }
    let (path, tail) = if let Some(rest) = raw.strip_prefix('"') {
        let (p, args) = rest.split_once('"')?;
        if !args.is_empty() && !args.starts_with(' ') {
            return None;
        }
        (p, args.trim())
    } else {
        let end = raw.to_ascii_lowercase().find(".exe")? + 4;
        if !raw[end..].is_empty() && !raw[end..].starts_with(' ') {
            return None;
        }
        (&raw[..end], raw[end..].trim())
    };
    let file = leaf(path);
    if file == "msiexec.exe" {
        let id = reg.key.rsplit('\\').next()?;
        let guid = uuid::Uuid::parse_str(id).ok()?;
        if guid.braced().to_string() != id.to_lowercase() {
            return None;
        }
        let compact = tail.to_lowercase().replace(' ', "");
        if !["/i", "/x"]
            .iter()
            .any(|flag| compact == format!("{flag}{}", id.to_lowercase()))
        {
            return None;
        }
        return Some(Official {
            exe: system("msiexec.exe"),
            args: vec!["/x".into(), id.into()],
            msi: true,
        });
    }
    if !plain_local(path) || !inside(path, dir) || extension(Path::new(path)) != "exe" {
        return None;
    }
    if !Path::new(path)
        .file_stem()?
        .to_str()?
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
    {
        return None;
    }
    let mut args = Vec::new();
    if file == "cmd.exe" || file == "powershell.exe" {
        return None;
    }
    for a in process::parse_windows_args(tail).ok()? {
        match a.to_ascii_lowercase().as_str() {
            "/silent" | "/verysilent" | "/s" | "-s" | "--silent" | "--fake-silent" | "/quiet"
            | "/qn" | "/log" => continue,
            "--uninstall" | "/uninstall" | "-uninstall" | "/uninst" | "--brand-quark"
            | "/run:winmenu" | "/norestart" | "--msedge" | "--system-level"
            | "--verbose-logging" | "--channel=stable" => args.push(a),
            _ => return None,
        }
    }
    let explicit = args.iter().any(|a| {
        a.eq_ignore_ascii_case("--uninstall")
            || a.eq_ignore_ascii_case("/uninstall")
            || a.eq_ignore_ascii_case("-uninstall")
    });
    if !(uninstaller("", path, "")
        || explicit && (path.eq_ignore_ascii_case(main) || file == "setup.exe"))
    {
        return None;
    }
    Some(Official {
        exe: path.into(),
        args,
        msi: false,
    })
}

pub(super) fn overlaps(r: &Registration, dir: &str) -> bool {
    let install = r.install.trim_end_matches('\\');
    install.eq_ignore_ascii_case(dir)
        || inside(install, dir)
        || inside(dir, install)
        || inside(&r.icon, dir)
        || inside(r.cmd.trim_start_matches('"'), dir)
}

fn malformed_executable(path: &str) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 64];
    if let Err(e) = file.read_exact(&mut header) {
        return e.kind() == std::io::ErrorKind::UnexpectedEof;
    }
    if &header[0..2] != b"MZ" {
        return true;
    }
    let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
    if file.seek(SeekFrom::Start(offset as u64)).is_err() {
        return false;
    }
    let mut signature = [0u8; 4];
    match file.read_exact(&mut signature) {
        Ok(()) => signature != *b"PE\0\0",
        Err(e) => e.kind() == std::io::ErrorKind::UnexpectedEof,
    }
}

fn dedicated(dir: &str, main: &str, name: &str) -> bool {
    let folder = name_id(&leaf(dir));
    let file = leaf(main);
    let exe = name_id(file.trim_end_matches(".exe"));
    folder.chars().count() >= 2 && (folder == exe || folder == name_id(name))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct TreeInfo {
    pub files: usize,
    pub bytes: u64,
    pub newest: u64,
}

pub(super) fn sole_tree(dir: &str, allowed: &[&str]) -> bool {
    inspect_tree(dir, allowed).is_some()
}

pub(super) fn inspect_tree(dir: &str, allowed: &[&str]) -> Option<TreeInfo> {
    let mut info = TreeInfo::default();
    if protected(dir) {
        return None;
    }
    let mut todo = vec![PathBuf::from(dir)];
    let mut budget = 12000;
    while let Some(d) = todo.pop() {
        let Ok(entries) = fs::read_dir(d) else {
            return None;
        };
        for entry in entries {
            let Ok(e) = entry else { return None };
            let Ok(m) = e.metadata() else { return None };
            if budget == 0 || unsafe_entry(&m) {
                return None;
            }
            budget -= 1;
            let path = e.path();
            let base = leaf(&display(&path));
            if m.is_dir() {
                if version(&base).is_some()
                    || runtime(&base)
                    || matches!(
                        base.as_str(),
                        "common files" | "driverstore" | "windows" | "shared"
                    )
                {
                    return None;
                }
                todo.push(path)
            } else if extension(&path) == "sys"
                || (extension(&path) == "exe"
                    && !allowed
                        .iter()
                        .any(|v| v.eq_ignore_ascii_case(&display(&path))))
            {
                return None;
            }
            if !m.is_dir() {
                info.files += 1;
                info.bytes = info.bytes.checked_add(m.len())?;
            }
            info.newest = info.newest.max(m.last_write_time());
        }
    }
    Some(info)
}

pub(super) fn resolve(
    item: &SoftwareItem,
    inventory: &[Registration],
    other: &[SoftwareItem],
) -> Plan {
    let dir = root(&item.path);
    let mut plan = Plan {
        kind: "system".into(),
        dir: dir.clone(),
        exe: item.path.clone(),
        name: item.name.clone(),
        version: item.version.clone(),
        publisher: item.publisher.clone(),
        agent: item.agent_id.clone(),
        reg: None,
        official: None,
        exclusive: false,
        private_data: false,
        stamp: None,
        installer_stamp: None,
    };
    if item.component
        || item.path.starts_with("shell:")
        || !plain_local(&item.path)
        || protected(&dir)
        || runtime(&item.name.to_lowercase())
        || extension(Path::new(&item.path)) != "exe"
        || uninstaller(&item.name, &item.path, &item.args)
    {
        return plan;
    }
    plan.stamp = stamp(&item.path);
    let candidates: Vec<_> = inventory
        .iter()
        .filter(|r| {
            let same_file = !r.icon.is_empty() && r.icon.eq_ignore_ascii_case(&item.path);
            let publisher = item
                .publisher
                .as_ref()
                .is_none_or(|p| r.publisher.is_empty() || p.eq_ignore_ascii_case(&r.publisher));
            let location = r.install.eq_ignore_ascii_case(&dir)
                || inside(&r.icon, &dir)
                || inside(r.cmd.trim_start_matches('"'), &dir);
            publisher
                && location
                && (same_file
                    || product_matches(&item.name, r)
                        && (r.install.eq_ignore_ascii_case(&dir)
                            || root(&r.icon) == dir
                            || root(r.cmd.trim_matches('"')) == dir))
        })
        .collect();
    if candidates.len() > 1 {
        return plan;
    }
    let reg = candidates.first().copied();
    if reg.is_some_and(|r| !product_matches(&item.name, r))
        && other
            .iter()
            .any(|o| o.id != item.id && o.path.eq_ignore_ascii_case(&item.path))
    {
        return plan;
    }
    let separate = inventory
        .iter()
        .all(|r| Some(r) == reg || !overlaps(r, &dir))
        && other.iter().all(|o| {
            o.path.eq_ignore_ascii_case(&plan.exe) || !inside(&o.path, &dir) || o.component
        });
    let private = dedicated(&dir, &item.path, &item.name) && separate;
    if reg.is_none() && inventory.iter().any(|r| overlaps(r, &dir)) {
        return plan;
    }
    if let Some(r) = reg {
        if r.protected || runtime(&r.name.to_lowercase()) || r.name.trim().is_empty() {
            return plan;
        }
        plan.reg = Some(r.clone());
        plan.private_data = private
            && item.old_versions.is_empty()
            && !r.publisher.is_empty()
            && inventory.iter().all(|o| {
                o.key == r.key
                    || (!o.publisher.eq_ignore_ascii_case(&r.publisher)
                        && !product_matches(&r.name, o))
            });
        plan.official = command(&r.cmd, r, &item.path, &dir);
    } else if private && item.uninstall_links.len() == 1 {
        // A shortcut alone is usable only after a fresh scan verified the same product and directory.
        plan.official = command(
            &item.uninstall_links[0],
            &Registration::default(),
            &item.path,
            &dir,
        );
    } else if private
        && Path::new(&item.path)
            .parent()
            .is_some_and(|p| display(p).eq_ignore_ascii_case(&dir))
        && item.source == "手动添加"
        && plan.stamp.is_some()
        && sole_tree(&dir, &[&item.path])
    {
        plan.kind = "portable".into();
        plan.exclusive = true;
        return plan;
    }
    if let Some(cmd) = &plan.official {
        plan.installer_stamp = stamp(&cmd.exe);
        plan.exclusive = private
            && item.old_versions.is_empty()
            && Path::new(&item.path)
                .parent()
                .is_some_and(|p| display(p).eq_ignore_ascii_case(&dir));
        plan.private_data &= plan.exclusive;
        let damaged =
            !cmd.msi && !cmd.exe.eq_ignore_ascii_case(&plan.exe) && malformed_executable(&cmd.exe);
        if !damaged
            && Path::new(&cmd.exe).is_file()
            && plan.installer_stamp.is_some()
            && plan.stamp.is_some()
        {
            plan.kind = if cmd.msi { "msi" } else { "official" }.into()
        } else if !cmd.msi
            && plan.exclusive
            && reg.is_some()
            && plan.stamp.is_some()
            && (damaged || matches!(Path::new(&cmd.exe).try_exists(), Ok(false)))
            && sole_tree(&dir, &[&item.path, &cmd.exe])
        {
            plan.kind = "broken".into()
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn msi_requires_an_exact_product_and_no_extra_properties() {
        let id = "{457741B4-9677-4471-8931-188A37BB72F9}";
        let r = Registration {
            key: format!(r"HKCU\Software\Uninstall\{id}"),
            ..Default::default()
        };
        let parse = |s: &str| command(s, &r, r"C:\Apps\Demo\Demo.exe", r"C:\Apps\Demo");
        let good = parse(&format!("MsiExec.exe /I{id}")).unwrap();
        assert!(good.msi);
        assert_eq!(good.args, ["/x", id]);
        assert!(parse(&format!("msiexec.exe /x {id} /qn")).is_none());
        assert!(parse("msiexec.exe /x {457741B4-9677-4471-8931-188A37BB72F8}").is_none());
    }

    #[test]
    fn refuse_unknown_arguments_interpreters_and_escapes() {
        let examples = [
            r"cmd.exe /c uninstall.exe",
            r"C:\Apps\Demo\..\uninstall.exe",
            r"C:\Apps\Demo2\Uninstall.exe",
            r"C:\Apps\Demo\unins000.exe /D=C:\Windows",
            r"C:\Apps\Demo\powershell.exe --uninstall",
            r"\\server\demo\uninstall.exe",
            r"C:\Apps\Demo\demo.exe /s",
        ];
        for s in examples {
            assert!(
                command(
                    s,
                    &Registration::default(),
                    r"C:\Apps\Demo\demo.exe",
                    r"C:\Apps\Demo"
                )
                .is_none(),
                "{s}"
            );
        }
        assert!(protected(r"C:\Program Files\Common Files\MyPackage"));
        assert!(protected(r"C:\Windows\System32"));
        assert!(protected(r"C:\Users\Somebody\Desktop"));
        assert!(!inside(r"C:\Apps\Demo2\test.exe", r"C:\Apps\Demo"));
    }

    #[test]
    fn portable_must_have_a_dedicated_single_product_folder() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Solo");
        fs::create_dir(&folder).unwrap();
        let exe = folder.join("Solo.exe");
        fs::write(&exe, b"demo").unwrap();
        let row = RawSoftwareItem {
            link: None,
            path: display(&exe),
            name: "Solo".into(),
            version: None,
            publisher: None,
            args: String::new(),
            source: "手动添加".into(),
        };
        let item = merge(&[], vec![row], vec![]).unwrap().items.remove(0);
        assert_eq!(resolve(&item, &[], &[]).kind, "portable");
        let reg = Registration {
            icon: display(&exe),
            name: "Other".into(),
            protected: true,
            ..Default::default()
        };
        assert_eq!(resolve(&item, &[reg], &[]).kind, "system");
        fs::write(folder.join("Other.exe"), b"other").unwrap();
        assert_eq!(resolve(&item, &[], &[]).kind, "system");
    }
}
