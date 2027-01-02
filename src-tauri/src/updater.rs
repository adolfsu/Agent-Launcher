use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tempfile::NamedTempFile;
use tokio::sync::Mutex;

// The packager reads this same section from the final PE before signing.
#[used]
#[link_section = ".alkey"]
static KEY_BYTES: [u8; include_bytes!("../update-public-key.hex").len()] =
    *include_bytes!("../update-public-key.hex");

fn embedded_key() -> &'static str {
    std::str::from_utf8(&KEY_BYTES).unwrap_or_default()
}
const MAX_ASSET: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;
const PRODUCT: &str = "com.local.agent-launcher";

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Source {
    Cnb,
    Github,
}
impl Source {
    fn base(self) -> &'static str {
        match self {
            Self::Cnb => "https://cnb.cool/adolfsu/Agent-Launcher/-/releases",
            Self::Github => "https://github.com/adolfsu/Agent-Launcher/releases",
        }
    }
    fn other(self) -> Self {
        if self == Self::Cnb {
            Self::Github
        } else {
            Self::Cnb
        }
    }
    fn manifest(self) -> String {
        format!("{}/latest/download/latest.json", self.base())
    }
    fn asset(self, release: &Release) -> String {
        format!(
            "{}/download/v{}/agent-launcher.exe",
            self.base(),
            release.version
        )
    }
    fn name(self) -> &'static str {
        if self == Self::Cnb {
            "CNB"
        } else {
            "GitHub"
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    schema: u8,
    payload: String,
    signature: String,
}
#[derive(Debug, Clone, Deserialize)]
struct Release {
    product: String,
    platform: String,
    version: String,
    filename: String,
    size: u64,
    sha256: String,
    notes: String,
    pub_date: String,
}
#[derive(Debug, Serialize)]
struct UpdateInfo {
    current_version: String,
    version: String,
    notes: String,
    pub_date: String,
    source: Source,
}
#[derive(Debug, Serialize)]
pub struct CheckResult {
    available: bool,
    current_version: String,
    update: Option<UpdateInfo>,
    fallback_notice: Option<String>,
}
#[derive(Clone, Serialize)]
struct Progress {
    stage: &'static str,
    downloaded: u64,
    total: Option<u64>,
    percent: Option<u8>,
    source: Source,
}
#[derive(Default)]
pub struct UpdaterState {
    pending: Mutex<Option<(Source, Release)>>,
}

fn verify_manifest(raw: &[u8], key: &str) -> Result<Release, String> {
    let env: Envelope = serde_json::from_slice(raw).map_err(|_| "更新清单格式无效")?;
    let key: [u8; 32] = hex::decode(key.trim())
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or("更新公钥无效")?;
    let sig = hex::decode(&env.signature)
        .ok()
        .and_then(|s| Signature::from_slice(&s).ok())
        .ok_or("更新清单签名无效")?;
    VerifyingKey::from_bytes(&key)
        .map_err(|_| "更新公钥无效")?
        .verify_strict(env.payload.as_bytes(), &sig)
        .map_err(|_| "更新清单签名验证失败，已停止更新")?;
    let release: Release =
        serde_json::from_str(&env.payload).map_err(|_| "无法读取已签名的更新清单")?;
    let v = Version::parse(&release.version).map_err(|_| "发布版本号无效")?;
    if env.schema != 1
        || release.product != PRODUCT
        || release.platform != "windows-x86_64"
        || !cfg!(target_arch = "x86_64")
        || !v.pre.is_empty()
        || !v.build.is_empty()
        || release.filename != "agent-launcher.exe"
        || !(1..=MAX_ASSET).contains(&release.size)
        || hex::decode(&release.sha256).map_or(true, |bytes| bytes.len() != 32)
    {
        return Err("更新清单与本启动器不兼容".into());
    }
    Ok(release)
}

fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .user_agent("Agent-Launcher")
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("无法建立更新连接：{e}"))
}

enum Failure {
    Network(String),
    Missing,
    Stop(String),
}
impl Failure {
    fn network(e: reqwest::Error) -> Self {
        if e.status() == Some(reqwest::StatusCode::NOT_FOUND) {
            Self::Missing
        } else if e.is_timeout() {
            Self::Network("连接超时".into())
        } else if let Some(status) = e.status() {
            Self::Network(format!("HTTP {status}"))
        } else {
            Self::Network("网络连接中断".into())
        }
    }
}
async fn read_manifest(client: &Client, url: String, key: &str) -> Result<Release, Failure> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(Failure::network)?;
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await.map_err(Failure::network)? {
        if bytes.len() + chunk.len() > MAX_MANIFEST {
            return Err(Failure::Stop("更新清单过大".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    verify_manifest(&bytes, key).map_err(Failure::Stop)
}

#[tauri::command]
pub fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, UpdaterState>,
) -> Result<CheckResult, String> {
    let mut pending = state.pending.try_lock().map_err(|_| "正在检查或下载更新")?;
    *pending = None;
    let client = client()?;
    check_sources(
        &client,
        &app.package_info().version,
        &mut pending,
        Source::manifest,
        embedded_key(),
    )
    .await
}

async fn check_sources(
    client: &Client,
    current: &Version,
    pending: &mut Option<(Source, Release)>,
    url: impl Fn(Source) -> String,
    key: &str,
) -> Result<CheckResult, String> {
    let mut notice = None;
    let mut primary_missing = false;
    for source in [Source::Cnb, Source::Github] {
        match read_manifest(client, url(source), key).await {
            Ok(release) => {
                let available =
                    Version::parse(&release.version).map_err(|_| "版本号无效")? > *current;
                let update = available.then(|| UpdateInfo {
                    current_version: current.to_string(),
                    version: release.version.clone(),
                    notes: release.notes.clone(),
                    pub_date: release.pub_date.clone(),
                    source,
                });
                *pending = available.then_some((source, release));
                return Ok(CheckResult {
                    available,
                    current_version: current.to_string(),
                    update,
                    fallback_notice: notice,
                });
            }
            Err(Failure::Missing) if source == Source::Cnb => {
                primary_missing = true;
                notice = Some("CNB 尚未发布更新清单（HTTP 404），已切换至 GitHub".into());
            }
            Err(Failure::Missing) if primary_missing => {
                return Err("两个发布源都尚未提供更新清单，请稍后再查。".into())
            }
            Err(Failure::Missing) => {
                return Err(format!(
                    "{}；GitHub 尚未提供更新清单。",
                    notice.unwrap_or_default()
                ))
            }
            Err(Failure::Network(e)) if source == Source::Cnb => {
                notice = Some(format!("CNB 未能读取清单（{e}），已切换至 GitHub"))
            }
            Err(Failure::Network(e)) => {
                return Err(format!(
                    "{}；GitHub 也未能读取更新清单（{e}）。",
                    notice.unwrap_or_default()
                ))
            }
            Err(Failure::Stop(e)) => return Err(format!("{}：{e}", source.name())),
        }
    }
    unreachable!()
}

fn emit_progress(
    app: &AppHandle,
    source: Source,
    stage: &'static str,
    downloaded: u64,
    total: u64,
) {
    let _ = app.emit(
        "update-download-progress",
        Progress {
            stage,
            downloaded,
            total: Some(total),
            percent: Some((downloaded.saturating_mul(100) / total).min(100) as u8),
            source,
        },
    );
}
async fn download(
    client: &Client,
    url: String,
    release: &Release,
    dir: &Path,
    mut progress: impl FnMut(&'static str, u64),
) -> Result<NamedTempFile, Failure> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(15 * 60))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(Failure::network)?;
    let mut file = NamedTempFile::new_in(dir)
        .map_err(|e| Failure::Stop(format!("无法写入启动器目录：{e}")))?;
    let mut received = 0;
    let mut hash = Sha256::new();
    let mut tick = Instant::now();
    progress("started", 0);
    while let Some(chunk) = response.chunk().await.map_err(Failure::network)? {
        received += chunk.len() as u64;
        if received > release.size {
            return Err(Failure::Stop("下载内容与签名清单不符，已停止更新".into()));
        }
        hash.update(&chunk);
        file.write_all(&chunk)
            .map_err(|e| Failure::Stop(format!("保存更新文件失败：{e}")))?;
        if tick.elapsed() >= Duration::from_millis(100) {
            progress("progress", received);
            tick = Instant::now();
        }
    }
    if received < release.size {
        return Err(Failure::Network("下载提前结束".into()));
    }
    progress("verifying", received);
    if hex::encode(hash.finalize()) != release.sha256 {
        return Err(Failure::Stop("文件校验失败，已保留原版本".into()));
    }
    file.as_file()
        .sync_all()
        .map_err(|e| Failure::Stop(format!("写入更新失败：{e}")))?;
    Ok(file)
}

async fn download_mirrors(
    client: &Client,
    primary: Source,
    release: &Release,
    dir: &Path,
    url: impl Fn(Source) -> String,
    mut progress: impl FnMut(Source, &'static str, u64),
) -> Result<NamedTempFile, String> {
    let mut errors = vec![];
    for source in [primary, primary.other()] {
        match download(client, url(source), release, dir, |stage, n| {
            progress(source, stage, n)
        })
        .await
        {
            Ok(file) => return Ok(file),
            Err(Failure::Stop(e)) => return Err(format!("{}：{e}", source.name())),
            Err(Failure::Network(e)) => errors.push(format!("{}：{e}", source.name())),
            Err(Failure::Missing) => {
                errors.push(format!("{}：该版本的 EXE 尚不可用", source.name()))
            }
        }
    }
    Err(format!("下载失败（{}）；可以重试。", errors.join("；")))
}

#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, UpdaterState>) -> Result<(), String> {
    let mut pending = state.pending.try_lock().map_err(|_| "正在检查或下载更新")?;
    let (source, release) = pending.as_ref().ok_or("没有待安装的更新，请先检查更新")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("无法定位启动器目录")?;
    let mut last = *source;
    let file = download_mirrors(
        &client()?,
        *source,
        release,
        dir,
        |s| s.asset(release),
        |s, stage, n| {
            last = s;
            emit_progress(&app, s, stage, n, release.size);
        },
    )
    .await?;
    let silent = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().ok() == Some(false));
    tauri::async_runtime::spawn_blocking(move || {
        crate::replacement::replace_and_start(&exe, file, silent)
    })
    .await
    .map_err(|e| format!("更新任务未完成：{e}"))?
    .map_err(|e| format!("无法替换启动器：{e}"))?;
    emit_progress(&app, last, "restarting", release.size, release.size);
    *pending = None;
    app.exit(0);
    Ok(())
}
