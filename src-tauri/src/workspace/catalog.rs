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
    let mut lock = LIBRARY.lock().unwrap();
    let entries = lock.as_mut().map_err(|e| e.clone())?;
    let stored = read_library(&data("software.json"))?;
    if stored
        .iter()
        .map(RawSoftwareItem::id)
        .ne(entries.iter().map(RawSoftwareItem::id))
    {
        return Err("软件目录已在外部修改，请重启以重新读取".into());
    }
    let mut next = entries.clone();
    if full {
        next.retain(|r| r.source == "手动添加");
    }
    if let Some(id) = replace {
        let i = next
            .iter()
            .position(|r| r.id() == id)
            .ok_or("原软件已变更")?;
        next.remove(i);
    }
    for item in items {
        if let Some(old) = next
            .iter_mut()
            .find(|r| r.id() == item.id() && r.source == item.source && r.name == item.name)
        {
            *old = item;
        } else {
            next.push(item)
        }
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
fn refresh_links() -> Result<Vec<String>, String> {
    let cache = data("start-menu-index.json");
    let Ok(bytes) = fs::read(&cache) else {
        return Ok(vec![]);
    };
    let Ok(mut previous) = serde_json::from_slice::<LinkTimes>(&bytes) else {
        return Ok(vec![]);
    };
    let current = link_times();
    if current == previous {
        return Ok(vec![]);
    }
    previous.retain(|path, _| current.contains_key(path));
    let changes: Vec<_> = current
        .iter()
        .filter(|(path, time)| previous.get(*path) != Some(*time))
        .take(32)
        .map(|(path, _)| path.clone())
        .collect();
    let mut warnings = vec![];
    if !changes.is_empty() {
        let (items, w) = discover_sources(&changes)?;
        if !items.is_empty() {
            update(items, None, false)?
        }
        warnings = w;
        for path in changes {
            previous.insert(path.clone(), current[&path]);
        }
    }
    save(&cache, &previous)?;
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
        update(items, None, w.is_empty())?;
        warnings = w;
        if let Err(e) = save(&data("start-menu-index.json"), &snapshot) {
            warnings.push(e)
        }
    } else if incremental
        && LIBRARY
            .lock()
            .unwrap()
            .as_ref()
            .is_ok_and(|rows| !rows.is_empty())
    {
        if let Ok(_guard) = SCAN.try_lock() {
            match refresh_links() {
                Ok(w) => warnings = w,
                Err(e) => warnings.push(e),
            }
        }
    }
    let items = LIBRARY.lock().unwrap().clone().unwrap_or_else(|e| {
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

#[tauri::command]
pub async fn software_icon(id: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let item = find(&id).ok()?;
        if item.path.starts_with("shell:") {
            return crate::store_app::icon(&item.path);
        }
        let path = Path::new(&item.path);
        let meta = path.metadata().ok()?;
        let file = data("icons").join(format!("{}-{}-{}.txt", id, modified_at(&meta)?, meta.len()));
        if let Ok(s) = fs::read_to_string(&file) {
            return Some(s);
        }
        let icon = crate::icons::extract_exe_icon(path)?;
        let _ = fs::create_dir_all(file.parent()?);
        let _ = fs::write(file, &icon);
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
    fn catalog_preserves_arguments_and_distinct_paths() {
        let item = RawSoftwareItem {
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
