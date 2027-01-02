use super::*;
use crate::models::{AgentKind, LaunchMode};
use std::sync::LazyLock;
use tauri_plugin_dialog::DialogExt;

pub(super) fn data(name: &str) -> PathBuf {
    crate::storage::config_path().with_file_name(name)
}
pub(super) fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let dir = path.parent().ok_or("无效存储目录")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut tmp, value).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Library {
    version: u32,
    items: Vec<RawSoftwareItem>,
}
pub(super) fn read_library(path: &Path) -> Result<Vec<RawSoftwareItem>, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(vec![]);
    }
    let library: Library = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|_| "软件目录损坏，已保留原件并暂停写入")?;
    if library.version != 1 {
        return Err("软件目录版本不兼容，已禁止重扫覆盖".into());
    }
    Ok(library.items)
}
static LIBRARY: LazyLock<Mutex<Result<Vec<RawSoftwareItem>, String>>> =
    LazyLock::new(|| Mutex::new(read_library(&data("software.json"))));
static SCAN: Mutex<()> = Mutex::new(());
impl RawSoftwareItem {
    pub(super) fn id(&self) -> String {
        software_id(&self.path, &self.args)
    }
    pub(super) fn recognized(&self) -> bool {
        let file = Path::new(&self.path).file_name().unwrap_or_default();
        crate::registry::builtin_signatures().iter().any(|sig| {
            sig.exe_names.iter().any(|s| file.eq_ignore_ascii_case(s))
                || sig.appx_id.is_some_and(|i| self.path.ends_with(i))
        })
    }
    fn agent(&self) -> Result<AgentEntry, String> {
        if identify::uninstaller(&self.name, &self.path, &self.args)
            || identify::runtime(&self.name.to_lowercase())
            || self.path.to_lowercase().contains(r"\package cache\")
        {
            return Err("请在 Windows 已安装应用中管理此组件".into());
        }
        let store = self.path.starts_with(r"shell:AppsFolder\");
        let path = Path::new(&self.path);
        if !store && (!path.is_absolute() || extension(path) != "exe" || !path.is_file()) {
            return Err("软件路径已失效，请手选改址".into());
        }
        Ok(AgentEntry {
            id: self.id(),
            name: self.name.clone(),
            signature_id: None,
            kind: AgentKind::Desktop,
            launch_mode: if store {
                LaunchMode::Appx
            } else {
                LaunchMode::Executable
            },
            executable_path: self.path.clone(),
            args: self.args.clone(),
            working_dir: None,
            process_names: vec![],
            description: String::new(),
            tags: vec![],
            pinned: false,
            is_auto_detected: false,
        })
    }
}
pub(super) fn update(
    items: Vec<RawSoftwareItem>,
    replace: Option<&str>,
    full: bool,
) -> Result<(), String> {
    update_library(items, replace, full, None)
}

fn update_library(
    items: Vec<RawSoftwareItem>,
    replace: Option<&str>,
    full: bool,
    menu: Option<&LinkTimes>,
) -> Result<(), String> {
    let mut lock = LIBRARY.lock().unwrap();
    let entries = lock.as_mut().map_err(|e| e.clone())?;
    let stored = read_library(&data("software.json"))?;
    if stored != *entries {
        return Err("软件目录已在外部修改，请重启以重新读取".into());
    }
    let mut next = entries.clone();
    if full {
        next.retain(|r| r.source == "手动添加" || (menu.is_some() && r.source == "开始菜单"));
    }
    if let Some(current) = menu {
        reconcile_links(&mut next, current, &items);
    }
    if let Some(id) = replace {
        let i = next
            .iter()
            .position(|r| r.id() == id)
            .ok_or("原软件已变更")?;
        next.remove(i);
    }
    for item in items {
        if let Some(old) = next.iter_mut().find(|r| {
            r.link == item.link
                && r.source == item.source
                && r.name == item.name
                && r.id() == item.id()
        }) {
            *old = item;
        } else {
            next.push(item)
        }
    }
    if next == *entries {
        return Ok(());
    }
    let library = Library {
        version: 1,
        items: next,
    };
    save(&data("software.json"), &library)?;
    *entries = library.items;
    Ok(())
}
pub(super) fn forget_removed(exe: &str) -> Result<(), String> {
    let _guard = SCAN.lock().unwrap();
    let mut lock = LIBRARY.lock().unwrap();
    let entries = lock.as_mut().map_err(|e| e.clone())?;
    let mut next = read_library(&data("software.json"))?;
    next.retain(|r| !r.path.eq_ignore_ascii_case(exe));
    let next = Library {
        version: 1,
        items: next,
    };
    save(&data("software.json"), &next)?;
    *entries = next.items;
    Ok(())
}
type LinkTimes = std::collections::BTreeMap<PathBuf, u64>;

fn link_times() -> LinkTimes {
    let mut links = LinkTimes::new();
    let mut pending: Vec<_> = ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| {
            (
                PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                0,
            )
        })
        .collect();
    let mut remaining = 4000;
    while let Some((dir, depth)) = pending.pop() {
        if !local(&dir)
            || !dir
                .symlink_metadata()
                .is_ok_and(|meta| !unsafe_entry(&meta))
        {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if remaining == 0 {
                return links;
            }
            remaining -= 1;
            let Ok(meta) = entry.metadata() else { continue };
            if unsafe_entry(&meta) {
                continue;
            }
            if meta.is_dir() && depth < 5 {
                pending.push((entry.path(), depth + 1));
            } else if extension(&entry.path()) == "lnk" {
                links.insert(entry.path(), meta.last_write_time());
            }
        }
    }
    links
}
// Older libraries have no .lnk provenance. Keep their rows until the matching
// shortcuts have been read, including when migration spans several batches.
fn reconcile_links(
    rows: &mut Vec<RawSoftwareItem>,
    current: &LinkTimes,
    items: &[RawSoftwareItem],
) {
    let replaced: HashSet<_> = items.iter().filter_map(|r| r.link.as_ref()).collect();
    let known: HashSet<_> = rows.iter().filter_map(|r| r.link.clone()).collect();
    rows.retain(|row| {
        if row.source != "开始菜单" {
            return true;
        }
        if let Some(link) = &row.link {
            return !replaced.contains(link)
                && (current.contains_key(link) || !matches!(link.try_exists(), Ok(false)));
        }
        current.keys().any(|path| {
            path.file_stem()
                .is_some_and(|name| name.eq_ignore_ascii_case(&row.name))
                && !replaced.contains(path)
                && !known.contains(path)
        })
    });
}

#[derive(Serialize, Deserialize, Default)]
struct LinkIndex {
    times: LinkTimes,
    failures: std::collections::BTreeMap<PathBuf, LinkFailure>,
}

#[derive(Serialize, Deserialize)]
struct LinkFailure {
    stamp: u64,
    attempts: u32,
    retry_at: u64,
}

impl LinkIndex {
    fn changes(&self, current: &LinkTimes, now: u64) -> Vec<PathBuf> {
        let mut pending = vec![];
        for (path, stamp) in current {
            if self.times.get(path) == Some(stamp) {
                continue;
            }
            let failure = self.failures.get(path).filter(|f| f.stamp == *stamp);
            if failure.is_some_and(|f| f.retry_at > now) {
                continue;
            }
            pending.push((failure.map_or((0, 0), |f| (f.attempts, f.retry_at)), path));
        }
        // Untried links always get a turn, even if the first 32 repeatedly fail.
        pending.sort_unstable();
        pending
            .into_iter()
            .take(32)
            .map(|(_, path)| path.clone())
            .collect()
    }

    fn record(
        &mut self,
        current: &LinkTimes,
        attempted: &[PathBuf],
        items: &[RawSoftwareItem],
        now: u64,
    ) {
        self.times
            .retain(|path, stamp| current.get(path) == Some(stamp));
        self.failures
            .retain(|path, f| current.get(path) == Some(&f.stamp));
        let succeeded: HashSet<_> = items.iter().filter_map(|i| i.link.as_ref()).collect();
        for path in attempted {
            let stamp = current[path];
            if succeeded.contains(path) {
                self.times.insert(path.clone(), stamp);
                self.failures.remove(path);
            } else {
                let attempts = self
                    .failures
                    .get(path)
                    .map_or(1, |f| f.attempts.saturating_add(1).min(8));
                let delay = if attempts == 1 {
                    0
                } else {
                    5 << (attempts - 2)
                };
                self.failures.insert(
                    path.clone(),
                    LinkFailure {
                        stamp,
                        attempts,
                        retry_at: now + delay,
                    },
                );
            }
        }
    }
}

fn refresh_links() -> Result<Vec<String>, String> {
    let cache = data("start-menu-index.json");
    // A pre-0.8.2 time-only index cannot identify the old target. Rebuild it lazily.
    let mut index = fs::read(&cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<LinkIndex>(&bytes).ok())
        .unwrap_or_default();
    let current = link_times();
    let now = now_secs();
    let changes = index.changes(&current, now);
    let (items, warnings) = if changes.is_empty() {
        (vec![], vec![])
    } else {
        discover_sources(&changes)?
    };
    let deleted = index
        .times
        .keys()
        .chain(index.failures.keys())
        .any(|p| !current.contains_key(p));
    let orphaned = LIBRARY.lock().unwrap().as_ref().is_ok_and(|rows| {
        rows.iter().any(|r| {
            r.source == "开始菜单" && r.link.as_ref().is_none_or(|p| !current.contains_key(p))
        })
    });
    if !changes.is_empty() || deleted || orphaned {
        index.record(&current, &changes, &items, now);
        update_library(items, None, false, Some(&current))?;
        save(&cache, &index)?;
    }
    Ok(warnings)
}
pub fn software_catalog(
    agents: &[AgentEntry],
    scan: bool,
    incremental: bool,
) -> Result<SoftwareCatalog, String> {
    let mut warnings = vec![];
    if scan {
        let _guard = SCAN.try_lock().map_err(|_| "正在发现软件")?;
        LIBRARY.lock().unwrap().as_ref().map_err(Clone::clone)?;
        let snapshot = link_times();
        let (items, w) = run_software_discovery()?;
        if items.is_empty() {
            return Err("发现结果为空，已保留原目录".into());
        }
        let mut index = LinkIndex::default();
        let attempted = snapshot.keys().cloned().collect::<Vec<_>>();
        index.record(&snapshot, &attempted, &items, now_secs());
        update_library(items, None, w.is_empty(), Some(&snapshot))?;
        warnings = w;
        if let Err(e) = save(&data("start-menu-index.json"), &index) {
            warnings.push(e)
        }
    } else if incremental
        && (data("start-menu-index.json").exists()
            || LIBRARY
                .lock()
                .unwrap()
                .as_ref()
                .is_ok_and(|rows| !rows.is_empty()))
    {
        if let Ok(_guard) = SCAN.try_lock() {
            match refresh_links() {
                Ok(w) => warnings = w,
                Err(e) => warnings.push(e),
            }
        }
    }
    let library = LIBRARY.lock().unwrap().clone();
    if let Ok(items) = &library {
        let icons = data("icons");
        if icons.is_dir() {
            let paths: std::collections::HashMap<_, _> =
                items.iter().map(|item| (item.id(), &item.path)).collect();
            let _guard = ICON_WRITER.lock().unwrap();
            prune_icons(&icons, MAX_DISK_ICONS, |id, file| {
                paths
                    .get(id)
                    .is_some_and(|path| icon_name(id, Path::new(path)).as_deref() == Some(file))
            });
        }
    }
    let items = library.unwrap_or_else(|e| {
        warnings.push(e);
        vec![]
    });
    merge(agents, items, warnings)
}
pub(super) fn find(id: &str) -> Result<RawSoftwareItem, String> {
    LIBRARY
        .lock()
        .unwrap()
        .as_ref()
        .map_err(Clone::clone)?
        .iter()
        .find(|r| r.id() == id)
        .cloned()
        .ok_or("请刷新软件目录".into())
}
#[tauri::command]
pub async fn open_software(id: String, admin: Option<bool>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        process::start_agent(&find(&id)?.agent()?, None, admin.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn open_software_folder(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let item = find(&id)?;
        process::open_in_explorer(Path::new(&item.path))
    })
    .await
    .map_err(|e| e.to_string())?
}

const MAX_DISK_ICONS: usize = 256;
static ICON_WRITER: Mutex<()> = Mutex::new(());

fn icon_name(id: &str, path: &Path) -> Option<String> {
    let meta = path.metadata().ok()?;
    Some(format!(
        "{}-{}-{}.txt",
        id,
        meta.last_write_time(),
        meta.len()
    ))
}

// Only remove this application's own cache files, including the old seconds-based keys.
fn prune_icons(dir: &Path, limit: usize, valid: impl Fn(&str, &str) -> bool) {
    let Ok(files) = fs::read_dir(dir) else { return };
    let mut kept = Vec::new();
    for entry in files.flatten() {
        let name = entry.file_name();
        let Some(file) = name.to_str() else { continue };
        let Some(key) = file.strip_suffix(".txt") else {
            continue;
        };
        let mut parts = key.rsplitn(3, '-');
        let (Some(size), Some(stamp), Some(id)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if !id
            .strip_prefix("software-")
            .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            || stamp.parse::<u64>().is_err()
            || size.parse::<u64>().is_err()
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || unsafe_entry(&meta) {
            continue;
        }
        if valid(id, file) && meta.len() > 0 {
            kept.push((meta.last_write_time(), entry.path()));
        } else {
            let _ = fs::remove_file(entry.path());
        }
    }
    if kept.len() > limit {
        kept.sort_unstable_by_key(|(time, _)| std::cmp::Reverse(*time));
        for (_, path) in kept.into_iter().skip(limit) {
            let _ = fs::remove_file(path);
        }
    }
}

#[tauri::command]
pub async fn software_icon(id: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let item = find(&id).ok()?;
        if item.path.starts_with("shell:") {
            return crate::store_app::icon(&item.path);
        }
        let path = Path::new(&item.path);
        let dir = data("icons");
        let name = icon_name(&id, path)?;
        let file = dir.join(&name);
        if let Ok(s) = fs::read_to_string(&file) {
            if s.starts_with("data:image/png;base64,") {
                return Some(s);
            }
        }
        let icon = crate::icons::extract_exe_icon(path)?;
        let _guard = ICON_WRITER.lock().unwrap();
        if icon_name(&id, path).as_ref() != Some(&name) {
            return None;
        }
        if fs::create_dir_all(&dir).is_ok() {
            if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(&dir) {
                use std::io::Write;
                if tmp.write_all(icon.as_bytes()).is_ok() {
                    prune_icons(&dir, MAX_DISK_ICONS - 1, |other, _| other != id);
                    let _ = tmp.persist(file);
                }
            }
        }
        Some(icon)
    })
    .await
    .ok()
    .flatten()
}
#[tauri::command]
pub async fn add_software(
    app: tauri::AppHandle,
    folder: bool,
    replace: Option<String>,
    candidate: Option<String>,
) -> Result<Option<String>, String> {
    let dialog = app.dialog().file();
    let old = replace.as_deref().map(find).transpose()?;
    if let Some(path) = candidate {
        let original = old.ok_or("缺少原记录")?;
        if !find_candidates(&original.path).contains(&path) {
            return Err("候选已变化，请刷新".into());
        }
        return relocate(&app, original, path).map(Some);
    }
    let selected = if folder {
        dialog.blocking_pick_folder()
    } else {
        dialog.add_filter("程序", &["exe"]).blocking_pick_file()
    };
    let Some(path) = selected.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    let mut items = vec![];
    if folder && old.is_some() {
        return Err("请指定单个程序".into());
    }
    let paths = if folder {
        fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .flatten()
            .take(2000)
            .map(|e| e.path())
            .collect()
    } else {
        vec![path]
    };
    for path in paths {
        if extension(&path) != "exe" || !path.is_file() {
            continue;
        }
        let item = RawSoftwareItem {
            link: None,
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
            args: String::new(),
            publisher: None,
            version: None,
            source: "手动添加".into(),
        };
        if let Some(old) = &old {
            return relocate(&app, old.clone(), item.path).map(Some);
        }
        items.push(item)
    }
    if items.is_empty() {
        return Err("没有找到可用的 EXE".into());
    }
    update(items, replace.as_deref(), false)?;
    Ok(None)
}
fn relocate(
    app: &tauri::AppHandle,
    mut item: RawSoftwareItem,
    path: String,
) -> Result<String, String> {
    let old = item.id();
    if !confirm(app, &item.name, &item.path, &path, &item.args) {
        return Err("已取消改址".into());
    }
    item.path = path;
    item.publisher = None;
    item.version = None;
    item.source = "手动添加".into();
    item.link = None;
    let agent = item.agent()?;
    update(vec![item], Some(&old), false)?;
    Ok(agent.id)
}
pub fn confirm(app: &tauri::AppHandle, name: &str, old: &str, new: &str, args: &str) -> bool {
    let script = r#"
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
foreach($p in @($env:NOVA_OLD,$env:NOVA_NEW)) {
  try {
    $v=(Get-Item -LiteralPath $p -ErrorAction Stop).VersionInfo
    Write-Output ('发布者 '+$v.CompanyName+' · 版本 '+$v.FileVersion)
  } catch { Write-Output '发布者与版本未知' }
}"#;
    let info = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("NOVA_OLD", old)
        .env("NOVA_NEW", new)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut lines = info.lines();
    let before = lines.next().unwrap_or("未知");
    let after = lines.next().unwrap_or("未知");
    app.dialog()
        .message(format!(
            "{name}\n原路径  {old}\n{before}\n新路径  {new}\n{after}\n启动参数沿用  {args}"
        ))
        .title("确认修改路径")
        .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
        .blocking_show()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_cleanup_respects_live_ids_limit_and_unrelated_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for i in 0..5 {
            fs::write(root.join(format!("software-{i:016x}-100-20.txt")), b"png").unwrap();
        }
        fs::write(root.join("notes.txt"), b"keep").unwrap();
        let expired = "software-0000000000000001";
        prune_icons(root, 2, |id, _| id != expired);
        assert!(!root.join(format!("{expired}-100-20.txt")).exists());
        assert!(root.join("notes.txt").exists());
        assert_eq!(fs::read_dir(root).unwrap().count(), 3);
    }

    #[test]
    fn link_batches_prioritize_untried_and_retry_failed_items_without_advancing_them() {
        let current: LinkTimes = (0..36)
            .map(|n| (PathBuf::from(format!("{n:02}.lnk")), 7))
            .collect();
        let mut index = LinkIndex::default();
        let batch = index.changes(&current, 100);
        assert_eq!(batch.len(), 32);
        index.record(&current, &batch, &[], 100);
        assert!(index.times.is_empty());
        let next = index.changes(&current, 100);
        assert_eq!(next[0], PathBuf::from("32.lnk"));
        index.record(&current, &next, &[], 100);
        assert_eq!(index.changes(&current, 101).len(), 8);
        assert_eq!(index.changes(&current, 106).len(), 32);
    }

    #[test]
    fn replacing_one_menu_source_preserves_the_other_source_and_manual_rows() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("A/Sample.lnk");
        let second = root.path().join("B/Sample.lnk");
        let legacy: RawSoftwareItem = serde_json::from_value(serde_json::json!({
            "name":"Sample", "path":"old.exe", "source":"开始菜单"
        }))
        .unwrap();
        let mut a = legacy.clone();
        a.link = Some(first.clone());
        let mut b = legacy.clone();
        b.link = Some(second.clone());
        let mut manual = legacy.clone();
        manual.source = "手动添加".into();
        let mut rows = vec![a.clone(), b.clone(), legacy, manual.clone()];
        a.path = "new.exe".into();
        let current = LinkTimes::from([(first.clone(), 1), (second, 1)]);
        reconcile_links(&mut rows, &current, &[a]);
        assert_eq!(rows, [b, manual.clone()]);
        reconcile_links(&mut rows, &LinkTimes::from([(first, 1)]), &[]);
        assert_eq!(rows, [manual]);
    }

    #[test]
    fn menu_link_retarget_retry_and_delete() {
        // Isolate both the process-wide library and the Windows menu roots.
        if std::env::var_os("LAUNCHER_MENU_FIXTURE").is_none() {
            let root = tempfile::tempdir().unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "workspace::catalog::tests::menu_link_retarget_retry_and_delete",
                    "--nocapture",
                ])
                .env("APPDATA", root.path().join("user"))
                .env("ProgramData", root.path().join("common"))
                .env("LAUNCHER_MENU_FIXTURE", root.path())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let root = PathBuf::from(std::env::var_os("LAUNCHER_MENU_FIXTURE").unwrap());
        assert_eq!(
            data("software.json"),
            root.join("user/AgentLauncher/software.json")
        );
        let menu = root.join(r"user\Microsoft\Windows\Start Menu\Programs");
        fs::create_dir_all(&menu).unwrap();
        let link = menu.join("Sample.lnk");
        let first = root.join("First.exe");
        let second = root.join("Second.exe");
        let point = |target: &Path| {
            let status = Command::new("pwsh.exe").args(["-NoProfile", "-NonInteractive", "-Command",
                "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:TEST_LINK); $s.TargetPath=$env:TEST_TARGET; $s.Save()"])
                .env("TEST_LINK", &link).env("TEST_TARGET", target).creation_flags(CREATE_NO_WINDOW).status().unwrap();
            assert!(status.success());
        };
        let paths = || {
            read_library(&data("software.json"))
                .unwrap()
                .into_iter()
                .map(|i| PathBuf::from(i.path))
                .collect::<Vec<_>>()
        };
        save(&data("start-menu-index.json"), &LinkTimes::new()).unwrap();
        fs::write(&first, "one").unwrap();
        point(&first);
        refresh_links().unwrap();
        assert_eq!(paths(), std::slice::from_ref(&first));
        point(&second);
        refresh_links().unwrap();
        let retained = paths();
        fs::write(&second, "two").unwrap();
        refresh_links().unwrap();
        let retried = paths();
        fs::remove_file(link).unwrap();
        refresh_links().unwrap();
        assert_eq!(
            (retained, retried, paths()),
            (vec![first], vec![second], vec![])
        );
    }

    #[test]
    fn catalog_preserves_arguments_and_distinct_paths() {
        let item = RawSoftwareItem {
            link: None,
            name: "Demo".into(),
            path: r"C:\app.exe".into(),
            publisher: None,
            version: None,
            source: "test".into(),
            args: String::new(),
        };
        let mut variant = item.clone();
        variant.args = "-A".into();
        let mut other = item.clone();
        other.path = r"D:\app.exe".into();
        let result = merge(&[], vec![item.clone(), item, variant, other], vec![]).unwrap();
        assert_eq!(result.items.len(), 3);
    }
    #[test]
    fn opencode_catalog_entry_is_recognized_before_import() {
        let app = RawSoftwareItem {
            link: None,
            name: "OpenCode".into(),
            path: r"D:\Apps\Open Code\opencode-desktop.exe".into(),
            publisher: None,
            version: None,
            source: "开始菜单".into(),
            args: String::new(),
        };
        let mut helper = app.clone();
        helper.path = r"D:\Apps\Open Code\opencode-cli.exe".into();
        assert!(!helper.recognized());
        let row = merge(&[], vec![app], vec![]).unwrap().items.remove(0);
        assert!(row.recognized && !row.is_agent);
        assert_eq!(row.category, "Agent");
    }

    #[test]
    fn broken_catalog_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("software.json");
        fs::write(&p, b"{").unwrap();
        assert!(read_library(&p).is_err());
        assert_eq!(fs::read(p).unwrap(), b"{");
    }
    #[test]
    #[ignore = "读取本机软件目录"]
    fn discover_local() {
        let (rows, w) = run_software_discovery().unwrap();
        println!(
            "发现 {} 条，商店 {} 条，警告 {} 条",
            rows.len(),
            rows.iter().filter(|r| r.path.starts_with("shell:")).count(),
            w.len()
        );
        assert!(!rows.is_empty());
        if let Some(link) = link_times().keys().next() {
            let (changed, _) = discover_sources(std::slice::from_ref(link)).unwrap();
            assert!(changed.len() <= 1);
        }
    }
}
