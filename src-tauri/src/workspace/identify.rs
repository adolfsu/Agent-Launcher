use super::*;
#[cfg(test)]
mod tests;
use std::collections::{BTreeMap, HashMap};

pub(super) fn has(value: &str, words: &[&str]) -> bool {
    words.iter().any(|word| value.contains(word))
}

pub(super) fn uninstaller(name: &str, path: &str, args: &str) -> bool {
    let file = leaf(path);
    has(&name.to_lowercase(), &["卸载", "uninstall", "反安装"])
        || has(&file, &["uninstall", "卸载", "uninst.", "uninstaller"])
        || file.starts_with("unins")
        || args.split_whitespace().any(|arg| {
            matches!(
                arg.to_lowercase().as_str(),
                "/uninstall" | "--uninstall" | "-uninstall" | "/uninst" | "--remove-application"
            )
        })
        || file == "msiexec.exe" && args.to_lowercase().contains("/x")
}

pub(super) fn leaf(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

pub(super) fn runtime(value: &str) -> bool {
    has(
        value,
        &[
            "visual c++",
            "redistributable",
            "vc_redist",
            "webview2",
            "edgewebview",
            ".net runtime",
            ".net core",
            ".net desktop runtime",
            ".net framework",
            "asp.net core",
            "windows desktop runtime",
            "驱动",
            " driver",
            "graphics control",
            "显卡控制",
            "device software",
            "windows software development kit",
            "windows sdk",
            "windows app cert",
            "windows kits",
            "visual studio installer",
        ],
    )
}

fn component(name: &str, path: &str) -> bool {
    let path = path.to_lowercase();
    let value = format!("{} {}", name.to_lowercase(), path);
    runtime(&value)
        || has(
            &path,
            &[
                r"\windows\",
                r"\common files\",
                r"\windowsapps\",
                r"\windows mail\",
                r"\windows nt\",
                r"\windows media player\",
                r"\internet explorer\",
                r"\package cache\",
                r"\systemapps\",
                r"\driverstore\",
            ],
        )
        || path.starts_with("component:")
        || path.starts_with(r"shell:appsfolder\microsoft")
            && !has(
                &path,
                &[
                    ".office.",
                    ".outlook",
                    ".skype",
                    ".teams",
                    ".visualstudio",
                    ".edge",
                ],
            )
        || has(
            &value,
            &[
                "sysnotes",
                "便签",
                "便笺",
                "提示",
                "混合现实",
                "获取帮助",
                "配置工具",
                "修复工具",
                "更新程序",
                "天气",
                "控制面板",
                "intelgraphics",
                "nvidiacontrolpanel",
                "immersivecontrolpanel",
                "windows 安全中心",
                "opencode-cli.exe",
                "ksomisc.exe",
            ],
        )
        || [
            "update",
            "updater",
            "helper",
            "config",
            "repair",
            "help",
            "uninstall",
            "setup",
        ]
        .iter()
        .any(|k| {
            leaf(&path).trim_end_matches(".exe").ends_with(k)
                || name.to_lowercase().ends_with(&format!(" {k}"))
        })
}

fn category_for(name: &str, publisher: Option<&str>, path: &str) -> String {
    let v = format!("{name} {} {}", publisher.unwrap_or_default(), leaf(path)).to_lowercase();
    for (category, keys) in [
        (
            "电商",
            &[
                "千牛",
                "aliworkbench",
                "拼多多",
                "pddworkbench",
                "商家工作台",
            ][..],
        ),
        (
            "浏览器",
            &[
                "msedge",
                "firefox",
                "chrome.exe",
                "夸克",
                "browser",
                "浏览器",
            ],
        ),
        (
            "通讯",
            &[
                "微信",
                "weixin.exe",
                "wxwork",
                "qq.exe",
                "skype",
                "telegram",
                "discord",
                "钉钉",
                "飞书",
                "slack",
                "teams",
                "betterwxui",
            ],
        ),
        (
            "办公",
            &[
                "office", "wps", "word.exe", "excel", "outlook", "onenote", "办公", "notepad",
                "文案", "日历", "邮件", "kingsoft", "pdf", "snipaste",
            ],
        ),
        (
            "开发",
            &[
                "code.exe",
                "studio",
                "cursor",
                "jetbrains",
                "开发",
                "node.js",
                "python",
                "git bash",
                "docker",
                "postman",
                "agent-launcher",
            ],
        ),
        (
            "影音",
            &[
                "player",
                "music",
                "video",
                "影音",
                "播放器",
                "网易云",
                "花瓣",
                "photoshop",
                "adobe",
                "剪映",
            ],
        ),
        ("游戏", &["steam", "epic", "游戏", "game", "solitaire"]),
    ] {
        if category == "浏览器" && name.contains("网盘") {
            continue;
        }
        if has(&v, keys) {
            return category.into();
        }
    }
    if has(&v, &["drive", "网盘", "cloud", "同步"]) {
        return "云存储".into();
    }
    "其他".into()
}

// Only version-shaped components, never arbitrary numeric product names.
pub(super) fn version(s: &str) -> Option<Vec<u32>> {
    let clean = s
        .trim_start_matches("app-")
        .trim_start_matches('v')
        .trim_end_matches(['N', 'n']);
    let parts = clean
        .split('.')
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (parts.len() >= 3 && parts.len() <= 5).then_some(parts)
}

pub(super) fn root(path: &str) -> String {
    let lower = path.to_lowercase();
    let mut dir = Path::new(&lower).parent().unwrap_or(Path::new(""));
    for parent in dir.ancestors() {
        let name = parent.file_name().unwrap_or_default().to_string_lossy();
        if version(&name).is_some() {
            dir = parent.parent().unwrap_or(dir);
            break;
        }
    }
    dir.to_string_lossy().into_owned()
}

fn store_package(path: &str) -> Option<String> {
    let value = path.to_lowercase();
    if let Some(id) = value.strip_prefix(r"shell:appsfolder\") {
        return Some(id.split_once('!')?.0.into());
    }
    let dir = value.split_once(r"\windowsapps\")?.1.split('\\').next()?;
    let (id, rest) = dir.split_once('_')?;
    Some(format!("{}_{}", id, rest.rsplit_once('_')?.1))
}

fn launch_args(file: &str, args: &str) -> String {
    match (file, args.trim().to_lowercase().as_str()) {
        ("msedge.exe", "--source-shortcut-location=start-menu")
        | ("quark.exe", "--launch-from=startmenu --brand-quark")
        | ("aliworkbench.exe", "/run:winmenu")
        | ("ksolaunch.exe", "/prometheus /fromksolaunch /from=startmenu") => String::new(),
        _ => args.trim().to_owned(),
    }
}

fn identity(item: &SoftwareItem, packages: &HashMap<String, Vec<String>>) -> (String, String) {
    let path = item.path.to_lowercase();
    let file = leaf(&path);
    let args = launch_args(&file, &item.args);
    if args.is_empty() {
        if let Some(pkg) = store_package(&path) {
            if let Some(ids) = packages.get(&pkg).filter(|ids| ids.len() == 1) {
                return (ids[0].clone(), args);
            }
        }
    }
    if path.starts_with("shell:")
        || path.starts_with("component:")
        || !Path::new(&path).is_absolute()
    {
        return (path, args);
    }
    let mut base = root(&path);
    let mut exe = file.clone();
    if let Some(relative) = path.strip_prefix(&format!("{base}\\")) {
        if let Some((folder, rest)) = relative.split_once('\\') {
            if version(folder).is_some() {
                exe = rest.into();
            }
        }
    }
    if file == "doubao.exe" && base.ends_with(r"\doubao\app") {
        base.truncate(base.len() - 4);
    }
    if base.ends_with(r"\wps office") && matches!(file.as_str(), "wps.exe" | "et.exe" | "wpp.exe") {
        exe = "ksolaunch.exe".into();
    }
    (format!(r"{base}\{exe}"), args)
}

fn family(path: &str, agent: Option<&AgentEntry>) -> Option<String> {
    let file = leaf(path);
    let sig = agent
        .and_then(|a| a.signature_id.as_deref())
        .unwrap_or_default();
    let id = match (file.as_str(), sig) {
        ("opencode-desktop.exe" | "opencode.exe" | "opencode", _)
        | (_, "opencode-cli" | "opencode-desktop") => "opencode",
        ("antigravity.exe" | "agy.exe", _) | (_, "antigravity-cli" | "antigravity-desktop") => {
            "antigravity"
        }
        ("codex.exe" | "codex", _) | (_, "codex-desktop" | "codex-cli") => "codex",
        (_, "claude-desktop" | "claude-code") => "claude",
        _ => return None,
    };
    let cli = matches!(
        file.as_str(),
        "opencode.exe" | "opencode" | "agy.exe" | "codex.exe" | "codex"
    ) || sig.ends_with("-cli")
        || sig == "claude-code";
    Some(format!("{id}:{}", if cli { "cli" } else { "desktop" }))
}

fn title(name: &str, path: &str) -> String {
    let name = name.trim();
    if name.to_lowercase().ends_with(".exe") {
        return match leaf(path).as_str() {
            "msedge.exe" => "Microsoft Edge",
            "tabtip.exe" => "触摸键盘和手写面板",
            "ksolaunch.exe" | "wps.exe" | "et.exe" => "WPS Office",
            "doubao.exe" => "豆包",
            "quark.exe" => "夸克",
            "pddworkbench.exe" => "拼多多商家工作台",
            "aliworkbench.exe" => "千牛工作台",
            _ => &name[..name.len() - 4],
        }
        .to_owned();
    }
    if let Some((base, suffix)) = name.rsplit_once(" (") {
        if version(suffix.trim_end_matches(')')).is_some() {
            return base.into();
        }
    }
    name.into()
}

fn rank(i: &SoftwareItem) -> (bool, bool, bool, bool, bool, Option<Vec<u32>>, bool, String) {
    let version = Path::new(&i.path)
        .ancestors()
        .find_map(|p| version(p.file_name()?.to_str()?));
    (
        !i.missing,
        i.is_agent,
        i.path.starts_with("shell:"),
        i.source == "手动添加",
        version.is_none(),
        version,
        i.source == "开始菜单",
        i.id.clone(),
    )
}

fn name_score(i: &SoftwareItem) -> (bool, bool, bool, bool) {
    (
        i.is_agent,
        i.source != "App Paths",
        i.name
            .chars()
            .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
        i.source == "开始菜单",
    )
}

fn combine(i: &mut SoftwareItem, mut other: SoftwareItem) {
    let best = if name_score(i) >= name_score(&other) {
        i.name.clone()
    } else {
        other.name.clone()
    };
    if rank(i) < rank(&other) {
        std::mem::swap(i, &mut other);
    }
    i.name = best;
    i.aliases.push(other.pref_id);
    i.aliases.push(other.id);
    i.aliases.extend(other.aliases);
    i.publisher = i.publisher.take().or(other.publisher);
    i.recognized |= other.recognized && !i.is_agent;
    if i.version.is_none()
        || other.version.as_deref().and_then(version) > i.version.as_deref().and_then(version)
    {
        i.version = other.version
    }
    if i.path != other.path
        && Path::new(&i.path).ancestors().any(|p| {
            p.file_name()
                .and_then(|n| version(&n.to_string_lossy()))
                .is_some()
        })
    {
        if let Some(dir) = Path::new(&other.path).parent().filter(|p| {
            p.file_name()
                .and_then(|n| version(&n.to_string_lossy()))
                .is_some()
        }) {
            i.old_versions.push(display(dir))
        }
    }
    i.old_versions.extend(other.old_versions);
}

pub(super) fn merge(
    agents: &[AgentEntry],
    raw: Vec<RawSoftwareItem>,
    mut warnings: Vec<String>,
) -> Result<SoftwareCatalog, String> {
    let total = agents.len() + raw.len();
    let mut filtered = 0;
    let mut links = Vec::new();
    let mut packages: HashMap<String, Vec<String>> = HashMap::new();
    let mut rows = vec![];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    for (r, agent) in agents
        .iter()
        .map(|a| {
            (
                RawSoftwareItem {
                    link: None,
                    args: a.args.clone(),
                    name: a.name.clone(),
                    path: a.executable_path.clone(),
                    publisher: None,
                    version: None,
                    source: "Agent 列表".into(),
                },
                Some(a),
            )
        })
        .chain(raw.into_iter().map(|r| (r, None)))
    {
        if r.name.trim().is_empty() || uninstaller(&r.name, &r.path, &r.args) {
            filtered += 1;
            links.push(r);
            continue;
        }
        if r.path.starts_with("shell:") {
            if let Some(pkg) = store_package(&r.path) {
                let ids = packages.entry(pkg).or_default();
                let id = r.path.to_lowercase();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let missing = !r.path.starts_with("shell:")
            && !r.path.starts_with("component:")
            && match agent {
                Some(a) => {
                    a.launch_mode != crate::models::LaunchMode::Command
                        && process::resolve_program(
                            &r.path,
                            a.working_dir.as_deref().map(Path::new),
                            a.launch_mode == crate::models::LaunchMode::CliTerminal,
                        )
                        .is_err()
                }
                None => !Path::new(&r.path).is_file(),
            };
        let candidates = if missing && std::time::Instant::now() < deadline {
            agent
                .map(candidate_paths)
                .unwrap_or_else(|| find_candidates(&r.path))
        } else {
            vec![]
        };
        let id = agent
            .map(|a| format!("agent-{}", a.id))
            .unwrap_or_else(|| r.id());
        let mut aliases = vec![r.id()];
        if Path::new(&r.path).is_absolute() {
            aliases.push(software_id(
                &format!(r"{}\{}", root(&r.path), leaf(&r.path)),
                &r.args,
            ));
        }
        rows.push(SoftwareItem {
            family: family(&r.path, agent),
            pref_id: id.clone(),
            aliases,
            old_versions: vec![],
            uninstall_links: vec![],
            id,
            recognized: agent.is_none() && r.recognized(),
            name: title(&r.name, &r.path),
            publisher: r.publisher,
            version: r.version,
            path: r.path,
            args: r.args,
            source: r.source,
            agent_id: agent.map(|a| a.id.clone()),
            is_agent: agent.is_some(),
            missing,
            candidate_paths: candidates,
            needs_confirmation: missing,
            component: false,
            category: String::new(),
        });
    }
    let mut grouped: BTreeMap<_, SoftwareItem> = BTreeMap::new();
    for mut item in rows {
        let key = identity(&item, &packages);
        if !item.is_agent {
            item.pref_id = software_id(&key.0, &key.1);
        }
        if let Some(existing) = grouped.get_mut(&key) {
            combine(existing, item)
        } else {
            grouped.insert(key, item);
        }
    }
    let mut items: Vec<_> = grouped.into_values().collect();
    for link in links {
        let base = root(&link.path);
        let mut matches = items.iter_mut().filter(|i| {
            root(&i.path) == base
                && (link.name.replace("卸载", "").trim() == i.name
                    || leaf(&i.path) == "aliworkbench.exe" && link.name.contains("千牛")
                    || link.name.to_lowercase().replace("uninstall", "").trim()
                        == i.name.to_lowercase())
        });
        if let (Some(i), None) = (matches.next(), matches.next()) {
            i.publisher = i.publisher.take().or(link.publisher);
            i.version = i.version.take().or(link.version);
            i.uninstall_links.push(link.path);
        }
    }
    for item in &mut items {
        item.component = component(&item.name, &item.path);
        if leaf(&item.path) == "aliworkbench.exe" {
            if let Ok(entries) = fs::read_dir(root(&item.path)) {
                let mut versions: Vec<_> = entries
                    .flatten()
                    .filter_map(|e| {
                        let s = e.file_name().to_string_lossy().into_owned();
                        if !e.file_type().ok()?.is_dir() {
                            return None;
                        }
                        Some((version(&s)?, s, display(&e.path())))
                    })
                    .collect();
                versions.sort();
                if let Some((_, s, _)) = versions.pop() {
                    item.version = Some(s);
                }
                item.old_versions = versions.into_iter().map(|(_, _, p)| p).collect();
            }
        }
        item.category = if item.component {
            "系统组件".into()
        } else if item.is_agent || item.recognized {
            "Agent".into()
        } else {
            category_for(&item.name, item.publisher.as_deref(), &item.path)
        };
        if !item.is_agent {
            item.aliases.push(item.pref_id.clone());
        }
        item.aliases.retain(|id| *id != item.id);
        item.aliases.sort();
        item.aliases.dedup();
        item.uninstall_links.sort();
        item.uninstall_links.dedup();
        item.old_versions.sort();
        item.old_versions.dedup();
    }
    items.sort_by_key(|i| {
        (
            !i.is_agent,
            !agents
                .iter()
                .any(|a| Some(&a.id) == i.agent_id.as_ref() && a.pinned),
            i.category.clone(),
            i.name.to_lowercase(),
        )
    });
    if items.is_empty() {
        warnings.push("没有找到可显示的软件入口，请检查开始菜单和卸载注册表权限".into());
    }
    Ok(SoftwareCatalog {
        merged: total - filtered - items.len(),
        filtered,
        items,
        warnings,
        scanned_at: now_secs(),
    })
}
