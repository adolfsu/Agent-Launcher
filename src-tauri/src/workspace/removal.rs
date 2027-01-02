//! A preview token binds a user's choice to one executable and one live registration.
//! No paths, commands, registry keys or cleanup lists are accepted from the webview.
use super::*;
use policy::*;
use recycle::recycle;
use serde_json::{json, Value};
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
use tauri::Manager;
mod policy;
mod recycle;
#[cfg(test)]
mod tests;

const INVENTORY: &str = include_str!("removal/inventory.ps1");
const RELATED: &str = include_str!("removal/related.ps1");
const SETTINGS: &str = include_str!("removal/settings.ps1");
const PRUNE: &str = include_str!("removal/prune.ps1");
const LAUNCH: &str = r#"
$options=@{FilePath=$inputData.exe; Wait=$true; PassThru=$true; ErrorAction='Stop'}
if ($inputData.args.Count) {$options.ArgumentList=[string[]]$inputData.args}
$p=Start-Process @options
[PSCustomObject]@{code=$p.ExitCode} | ConvertTo-Json -Compress
"#;

fn system(name: &str) -> String {
    display(
        &PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join("System32")
            .join(name),
    )
}
fn shell<T: serde::de::DeserializeOwned>(
    script: &str,
    input: &impl Serialize,
) -> Result<T, String> {
    let payload = serde_json::to_string(input).map_err(|e| e.to_string())?;
    if payload.encode_utf16().count() > 30000 {
        return Err("关联项过多，已停止自动操作".into());
    }
    let code = format!(
        r#"$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$inputData=ConvertFrom-Json -InputObject $env:LAUNCHER_REMOVAL
Remove-Item Env:\LAUNCHER_REMOVAL
{script}"#
    );
    let out = Command::new(system(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &code])
        .env("LAUNCHER_REMOVAL", payload)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .take(300)
            .collect());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("系统没有返回可验证的结果 ({e})"))
}
fn inventory() -> Result<Vec<Registration>, String> {
    shell(INVENTORY, &json!({}))
}

#[derive(Serialize)]
pub struct Preview {
    token: String,
    kind: String,
    dir: String,
    product: String,
}
struct Ticket {
    at: Instant,
    id: String,
    plan: Plan,
}
const PREVIEW_TTL: Duration = Duration::from_secs(300);
static TICKETS: LazyLock<Mutex<std::collections::HashMap<String, Ticket>>> =
    LazyLock::new(Default::default);
static OPERATION: Mutex<()> = Mutex::new(());
static REVIEW: Mutex<Option<Review>> = Mutex::new(None);
struct Review {
    token: String,
    at: Instant,
    plan: Plan,
    candidates: Vec<Candidate>,
    locked: Vec<usize>,
    settings: Vec<Value>,
    backup: String,
    prefix: String,
}

fn lookup(app: &tauri::AppHandle, id: &str) -> Result<(Plan, Option<AgentEntry>), String> {
    let agents = app
        .state::<crate::AppState>()
        .config
        .lock()
        .unwrap()
        .agents
        .clone();
    let catalog = software_catalog(&agents, false, false)?;
    let item = catalog
        .items
        .iter()
        .find(|r| r.id == id)
        .ok_or("目录已变化，请重新扫描")?;
    let mut current = item.clone();
    if !item.uninstall_links.is_empty() {
        let (raw, w) = run_software_discovery()?;
        let live = merge(&agents, raw, w)?;
        current.uninstall_links.retain(|p| {
            live.items
                .iter()
                .any(|i| i.id == id && i.uninstall_links.contains(p))
        });
    }
    let agent = agents
        .into_iter()
        .find(|a| Some(&a.id) == item.agent_id.as_ref());
    let plan = resolve(&current, &inventory()?, &catalog.items);
    Ok((plan, agent))
}

fn register_preview(id: String, plan: Plan) -> Preview {
    let preview = Preview {
        product: plan
            .reg
            .as_ref()
            .map_or_else(|| plan.name.clone(), |r| r.name.clone()),
        kind: plan.kind.clone(),
        dir: plan.dir.clone(),
        token: uuid::Uuid::new_v4().to_string(),
    };
    let mut tickets = TICKETS.lock().unwrap();
    tickets.retain(|_, ticket| ticket.at.elapsed() <= PREVIEW_TTL);
    tickets.insert(
        preview.token.clone(),
        Ticket {
            at: Instant::now(),
            id,
            plan,
        },
    );
    preview
}

#[tauri::command]
pub async fn prepare_removal(app: tauri::AppHandle, id: String) -> Result<Preview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (plan, _) = lookup(&app, &id)?;
        Ok(register_preview(id, plan))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn system_uninstall() -> Result<(), String> {
    Command::new(
        PathBuf::from(system(""))
            .parent()
            .ok_or("Windows 目录无效")?
            .join("explorer.exe"),
    )
    .arg("ms-settings:appsfeatures")
    .spawn()
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    #[serde(default)]
    cleaned: usize,
    #[serde(default)]
    warnings: Vec<String>,
    #[serde(default)]
    backup: String,
    #[serde(default)]
    review: Vec<String>,
    #[serde(default)]
    locked: Vec<usize>,
    #[serde(default)]
    token: String,
    #[serde(default)]
    list_only: bool,
}

#[derive(Debug, Serialize, Clone)]
struct Candidate {
    path: String,
    created: u64,
    exact: bool,
    info: TreeInfo,
}
fn candidate_dirs(plan: &Plan, bases: &[PathBuf]) -> Vec<Candidate> {
    let paths = vec![];
    if !plan.private_data || identify::runtime(&plan.name.to_lowercase()) {
        return paths;
    }
    let Some(app) = &plan.reg else { return paths };
    let product = app.name.trim();
    if product.chars().count() < 3
        || product.contains(['\\', '/', ':', '*', '?', '"'])
        || product.ends_with('.')
    {
        return paths;
    }
    data_candidates(product, &plan.dir, bases.iter().cloned())
}

fn data_candidates(
    product: &str,
    install: &str,
    bases: impl IntoIterator<Item = PathBuf>,
) -> Vec<Candidate> {
    let mut paths = vec![];
    let product = product.to_lowercase();
    for base in bases {
        let Ok(children) = fs::read_dir(base) else {
            continue;
        };
        for e in children.flatten() {
            let path = display(&e.path());
            let name = e.file_name().to_string_lossy().to_lowercase();
            let exact = name == product;
            if !exact
                && ![".old", "-cache", " cache", "-old", ".bak"]
                    .iter()
                    .any(|suffix| name == format!("{product}{suffix}"))
            {
                continue;
            }
            if path.eq_ignore_ascii_case(install)
                || inside(&path, install)
                || inside(install, &path)
                || paths
                    .iter()
                    .any(|c: &Candidate| c.path.eq_ignore_ascii_case(&path))
            {
                continue;
            }
            if let (Some((created, _)), Some(info)) = (stamp(&path), inspect_tree(&path, &[])) {
                paths.push(Candidate {
                    path,
                    created,
                    exact,
                    info,
                });
            }
        }
    }
    paths
}
fn unchanged(c: &Candidate) -> bool {
    stamp(&c.path).is_some_and(|(created, _)| created == c.created)
        && inspect_tree(&c.path, &[]).as_ref() == Some(&c.info)
}
fn running(plan: &Plan) -> bool {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::Always),
    );
    sys.processes().values().any(|p| {
        p.exe()
            .map(|s| {
                let path = display(s);
                path.eq_ignore_ascii_case(&plan.exe) || (plan.exclusive && inside(&path, &plan.dir))
            })
            .unwrap_or_else(|| {
                p.name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&identify::leaf(&plan.exe))
            })
    })
}
fn gone(path: &str) -> bool {
    matches!(Path::new(path).try_exists(), Ok(false))
}
// Keep destructive OS operations behind one boundary for isolated execution tests.
struct RemovalIo {
    backups: PathBuf,
    data_dirs: Vec<PathBuf>,
    run: fn(&str, &Value) -> Result<Value, String>,
    recycle: fn(&str) -> Result<(), String>,
    running: fn(&Plan) -> bool,
}

impl RemovalIo {
    fn system() -> Self {
        Self {
            backups: data("UninstallBackups"),
            data_dirs: ["APPDATA", "LOCALAPPDATA", "ProgramData"]
                .into_iter()
                .filter_map(std::env::var_os)
                .map(PathBuf::from)
                .collect(),
            run: |script, input| shell(script, input),
            recycle,
            running,
        }
    }

    fn shell<T: serde::de::DeserializeOwned>(
        &self,
        script: &str,
        input: &Value,
    ) -> Result<T, String> {
        serde_json::from_value((self.run)(script, input)?).map_err(|e| e.to_string())
    }

    fn inventory(&self) -> Result<Vec<Registration>, String> {
        self.shell(INVENTORY, &json!({}))
    }
}

fn finish_official(io: &RemovalIo, plan: &Plan) -> Result<(), String> {
    let cmd = plan.official.as_ref().ok_or("缺少经核对的官方卸载程序")?;
    if stamp(&cmd.exe) != plan.installer_stamp || stamp(&plan.exe) != plan.stamp {
        return Err("程序文件已变化，请重新确认".into());
    }
    let result: Value = io
        .shell(LAUNCH, &json!(cmd))
        .map_err(|e| format!("官方卸载未启动或已取消，未清理残留。{e}"))?;
    match result["code"].as_i64() {
        Some(0) => {}
        Some(1602 | 1223 | 2) => return Err("官方卸载已取消或未完成，未清理残留".into()),
        Some(3010 | 1641) => return Err("官方程序要求重启，重启后请重新扫描，未清理残留".into()),
        Some(code) => return Err(format!("官方卸载未完成（返回值 {code}），未清理残留")),
        None => return Err("未取得官方卸载结果，未清理残留".into()),
    }
    // Start-Process -Wait waits for the process tree. Also verify the actual installation,
    // since some uninstallers return zero on cancel or hand off to an independent process.
    for _ in 0..20 {
        if gone(&plan.exe) && !(io.running)(plan) {
            if cmd.msi
                && io
                    .inventory()?
                    .iter()
                    .any(|r| Some(&r.key) == plan.reg.as_ref().map(|a| &a.key))
            {
                return Err("Windows Installer 仍有产品登记，未自动清理".into());
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(400))
    }
    Err("官方卸载已退出，但尚未确认程序移除。可能已取消或仍在卸载，未清理残留".into())
}

fn backup_path(io: &RemovalIo, name: &str) -> Result<(PathBuf, String), String> {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = Default::default();
    unsafe { GetLocalTime(&mut t) };
    let name: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    let prefix = format!("{}-{:04}{:02}{:02}", name, t.wYear, t.wMonth, t.wDay);
    let dir = io.backups.join(uuid::Uuid::new_v4().simple().to_string());
    if !plain_local(&display(&dir)) {
        return Err("备份目录不可用".into());
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok((dir, prefix))
}

struct CleanupSnapshot<'a> {
    related: &'a Value,
    candidates: &'a [Candidate],
    prefix: &'a str,
    dir_created: Option<u64>,
}

fn clean(
    io: &RemovalIo,
    plan: &Plan,
    snapshot: CleanupSnapshot<'_>,
    result: &mut Outcome,
    force: bool,
) -> Result<(), String> {
    let CleanupSnapshot {
        related,
        candidates,
        prefix,
        dir_created,
    } = snapshot;
    let current = io.inventory()?;
    if current.iter().any(|r| {
        Some(r) != plan.reg.as_ref()
            && (overlaps(r, &plan.dir) || Some(&r.key) == plan.reg.as_ref().map(|a| &a.key))
    }) {
        return Err("安装登记已变化或出现共享目录，已停止清理".into());
    }
    if (io.running)(plan) {
        return Err("检测到软件进程，已停止清理".into());
    }
    let same_dir = dir_created.is_some() && stamp(&plan.dir).map(|s| s.0) == dir_created;
    if force {
        let mut allowed = vec![plan.exe.as_str()];
        if let Some(cmd) = &plan.official {
            if stamp(&cmd.exe) != plan.installer_stamp {
                return Err("卸载器已变化，已停止清理".into());
            }
            allowed.push(&cmd.exe);
        }
        if !plan.exclusive
            || !same_dir
            || stamp(&plan.exe) != plan.stamp
            || !sole_tree(&plan.dir, &allowed)
        {
            return Err("目录不再独占或存在其他版本，不能强制移除".into());
        }
        (io.recycle)(&plan.dir)?;
        result.cleaned += 1;
    }
    if !gone(&plan.exe) {
        return Err("主程序仍存在，已停止清理".into());
    }
    if !plan.exclusive {
        result
            .warnings
            .push("目录归属或版本不唯一，已保留目录、服务、任务与数据".into());
    } else if !force && !gone(&plan.dir) {
        let allowed = plan
            .official
            .iter()
            .filter(|cmd| !cmd.msi)
            .map(|cmd| cmd.exe.as_str())
            .collect::<Vec<_>>();
        if same_dir && sole_tree(&plan.dir, &allowed) && (io.recycle)(&plan.dir).is_ok() {
            result.cleaned += 1
        } else {
            result
                .warnings
                .push("安装目录有其他程序、版本或受保护内容，已保留".into())
        }
    }
    let mut before = related.clone();
    if !plan.exclusive {
        before["tasks"] = json!([]);
        before["services"] = json!([]);
    }
    // Match target and file identity again. A replaced .lnk must survive.
    if let Some(links) = before["links"].as_array() {
        for link in links {
            let Some(p) = link["path"].as_str() else {
                continue;
            };
            if gone(p) || !link["target"].as_str().is_some_and(gone) {
                continue;
            }
            let check = r#"$link=(New-Object -ComObject WScript.Shell).CreateShortcut($inputData.path)
            (($link.TargetPath -eq $inputData.target) -and ($link.Arguments -ceq $inputData.args) -and
              ([string](Get-Item -LiteralPath $inputData.path).LastWriteTimeUtc.Ticks -eq $inputData.stamp)) | ConvertTo-Json"#;
            if io.shell::<bool>(check, link).unwrap_or(false) && (io.recycle)(p).is_ok() {
                result.cleaned += 1
            } else {
                result
                    .warnings
                    .push("快捷方式发生变化或无法回收，已跳过".into())
            }
        }
    }
    let remove_key = plan.reg.as_ref().is_some_and(|app| {
        let path_match =
            app.install.eq_ignore_ascii_case(&plan.dir) || inside(&app.icon, &plan.dir);
        let target = app.icon.eq_ignore_ascii_case(&plan.exe)
            || plan
                .official
                .as_ref()
                .is_some_and(|cmd| !cmd.msi && inside(&cmd.exe, &plan.dir) && gone(&cmd.exe));
        let independent = app.install.eq_ignore_ascii_case(&plan.dir)
            || plan.official.as_ref().is_some_and(|cmd| {
                !cmd.msi && inside(&cmd.exe, &plan.dir) && !cmd.exe.eq_ignore_ascii_case(&plan.exe)
            });
        path_match
            && independent
            && target
            && plan.exclusive
            && !plan.official.as_ref().is_some_and(|cmd| cmd.msi)
    });
    let input = json!({"before":before,"app":plan.reg,"backup":result.backup,"exe":plan.exe,"prefix":prefix,"removeKey":remove_key});
    match io.shell::<Outcome>(PRUNE, &input) {
        Ok(done) => {
            result.cleaned += done.cleaned;
            result.warnings.extend(done.warnings)
        }
        Err(e) => result
            .warnings
            .push(format!("系统登记清理未完成，备份已保留。{e}")),
    }
    let others = current.iter().any(|r| {
        Some(r) != plan.reg.as_ref()
            && plan.reg.as_ref().is_some_and(|a| {
                r.publisher.eq_ignore_ascii_case(&a.publisher)
                    || r.name.eq_ignore_ascii_case(&a.name)
            })
    });
    let review: Vec<_> = candidates
        .iter()
        .filter(|c| !gone(&c.path))
        .cloned()
        .collect();
    let mut settings = vec![];
    if !others && plan.private_data {
        for original in related["settings"].as_array().into_iter().flatten() {
            let check = io.shell::<Vec<Value>>(SETTINGS, &json!({"plan":plan,"expected":original}));
            if let Ok(rows) = check {
                if let Some(value) = rows.into_iter().find(|r| r == original) {
                    settings.push(value);
                }
            }
        }
    }
    if !review.is_empty() || !settings.is_empty() {
        result.token = uuid::Uuid::new_v4().to_string();
        for c in &review {
            if others || !unchanged(c) || current.iter().any(|r| overlaps(r, &c.path)) {
                result.locked.push(result.review.len());
            }
            let reason = if c.exact {
                "与产品同名"
            } else {
                "名称相近"
            };
            result.review.push(format!(
                "{} （{reason}，{} 个文件，{} 字节）",
                c.path, c.info.files, c.info.bytes
            ));
        }
        for row in &settings {
            if row["verified"] != true {
                result.locked.push(result.review.len());
            }
            result
                .review
                .push(row["key"].as_str().unwrap_or_default().into())
        }
        *REVIEW.lock().unwrap() = Some(Review {
            token: result.token.clone(),
            at: Instant::now(),
            plan: plan.clone(),
            candidates: review,
            locked: result.locked.clone(),
            settings,
            backup: result.backup.clone(),
            prefix: prefix.into(),
        });
    }
    Ok(())
}

fn execute_with(
    io: &RemovalIo,
    plan: &Plan,
    mode: &str,
    agent: Option<&AgentEntry>,
    progress: impl Fn(&str),
) -> Result<Outcome, String> {
    let portable = plan.kind == "portable";
    let force = mode == "force";
    if !matches!(
        (plan.kind.as_str(), mode),
        ("portable" | "msi" | "official", "clean" | "normal") | ("broken", "force")
    ) {
        return Err("没有匹配的卸载方式，请使用系统设置".into());
    }
    if portable && mode == "normal" {
        return Ok(Outcome {
            list_only: true,
            ..Default::default()
        });
    }
    progress("正在检查运行状态");
    if (io.running)(plan) {
        return Err("软件仍在运行，请先关闭软件和托盘进程，再重试".into());
    }
    progress("正在备份软件身份和关联项");
    let (folder, prefix) = backup_path(io, &plan.name)?;
    let mut related: Value = io.shell(
        RELATED,
        &json!({"exe":plan.exe,"dir":plan.dir,"uninstaller":plan.official.as_ref().filter(|c|!c.msi).map(|c|&c.exe)}),
    )?;
    if plan.private_data {
        related["settings"] = io.shell(SETTINGS, &json!({"plan":plan}))?;
    }
    let candidates = candidate_dirs(plan, &io.data_dirs);
    let dir_created = stamp(&plan.dir).map(|s| s.0);
    save(
        &folder.join("snapshot.json"),
        &json!({"identity":plan,"related":related,"data":candidates,"agent":agent}),
    )?;
    let mut result = Outcome {
        backup: display(&folder),
        ..Default::default()
    };
    if (io.running)(plan) {
        return Err("软件正在运行，请关闭后再重试".into());
    }
    if let Some(app) = &plan.reg {
        if !io.inventory()?.contains(app) {
            return Err("卸载登记已变化，请重新确认".into());
        }
    }
    if !force && !portable {
        progress("等待官方卸载完成，请留意厂商窗口");
        finish_official(io, plan)?;
    }
    if mode != "normal" {
        progress("正在复查残留、备份登记并移入回收站");
        if let Some(w) = related["warnings"].as_array() {
            result
                .warnings
                .extend(w.iter().filter_map(|s| s.as_str().map(String::from)))
        }
        if let Err(e) = clean(
            io,
            plan,
            CleanupSnapshot {
                related: &related,
                candidates: &candidates,
                prefix: &prefix,
                dir_created,
            },
            &mut result,
            force || portable,
        ) {
            if !gone(&plan.exe) {
                return Err(e);
            }
            result.warnings.push(e);
        }
    }
    progress("正在更新软件目录");
    Ok(result)
}

fn execute(
    plan: &Plan,
    mode: &str,
    agent: Option<&AgentEntry>,
    progress: impl Fn(&str),
) -> Result<Outcome, String> {
    execute_with(&RemovalIo::system(), plan, mode, agent, progress)
}

#[tauri::command]
pub async fn run_removal(
    app: tauri::AppHandle,
    token: String,
    mode: String,
    progress: tauri::ipc::Channel<String>,
) -> Result<Outcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = OPERATION.try_lock().map_err(|_| "已有卸载任务正在运行")?;
        let ticket = TICKETS
            .lock()
            .unwrap()
            .remove(&token)
            .ok_or("请重新确认软件")?;
        let _ = progress.send("正在重新核对软件身份".into());
        let (plan, agent) = lookup(&app, &ticket.id)?;
        if ticket.at.elapsed() > PREVIEW_TTL || ticket.plan != plan {
            return Err("软件信息已变化，请重新确认".into());
        }
        let mut result = execute(&plan, &mode, agent.as_ref(), |s| {
            let _ = progress.send(s.to_owned());
        })?;
        if !result.list_only {
            if let Err(e) = forget_removed(&plan.exe) {
                result.warnings.push(format!("目录刷新失败。{e}"))
            }
        }
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn review_removal(token: String, indices: Vec<usize>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = OPERATION.try_lock().map_err(|_| "已有卸载任务正在运行")?;
        let review = REVIEW.lock().unwrap().take().ok_or("清单已过期")?;
        if review.token != token
            || review.at.elapsed() > Duration::from_secs(600)
            || !gone(&review.plan.exe)
        {
            return Err("软件状态已变化，请勿继续清理".into());
        }
        RemovalIo::system().review(&review, &indices)
    })
    .await
    .map_err(|e| e.to_string())?
}

impl RemovalIo {
    fn review(&self, review: &Review, indices: &[usize]) -> Result<usize, String> {
        let current = self.inventory()?;
        let mut count = 0;
        for (index, c) in review.candidates.iter().enumerate() {
            if indices.contains(&index)
                && !review.locked.contains(&index)
                && unchanged(c)
                && !current.iter().any(|r| {
                    overlaps(r, &c.path)
                        || overlaps(r, &review.plan.dir)
                        || review
                            .plan
                            .reg
                            .as_ref()
                            .is_some_and(|a| r.publisher.eq_ignore_ascii_case(&a.publisher))
                })
                && (self.recycle)(&c.path).is_ok()
            {
                count += 1
            }
        }
        if !current.iter().any(|r| {
            overlaps(r, &review.plan.dir)
                || review
                    .plan
                    .reg
                    .as_ref()
                    .is_some_and(|a| r.publisher.eq_ignore_ascii_case(&a.publisher))
        }) {
            for (n, row) in review.settings.iter().enumerate() {
                if !indices.contains(&(review.candidates.len() + n)) || row["verified"] != true {
                    continue;
                }
                let file = PathBuf::from(&review.backup)
                    .join(format!("{}-settings-{n}.reg", review.prefix));
                if plain_local(&display(&file))
                    && self
                        .shell::<bool>(
                            SETTINGS,
                            &json!({"plan":review.plan,"expected":row,"backup":file}),
                        )
                        .unwrap_or(false)
                {
                    count += 1
                }
            }
        }
        Ok(count)
    }
}
