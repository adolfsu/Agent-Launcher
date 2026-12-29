use crate::models::{AgentEntry, LaunchMode, ScanCandidate};
use crate::registry::{builtin_signatures, is_claude_desktop_image, CLAUDE_DESKTOP_APPX};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Deserialize)]
struct RawDiscoveredItem {
    name: String,
    path: String,
    source: String,
    kind_hint: String,
}

impl RawDiscoveredItem {
    fn is_claude_desktop_appx(&self) -> bool {
        self.kind_hint == "appx" && self.path.eq_ignore_ascii_case(CLAUDE_DESKTOP_APPX)
    }
}

#[derive(Deserialize)]
struct Discovery {
    items: Vec<RawDiscoveredItem>,
    warnings: Vec<String>,
    completed: u32,
}

#[derive(Serialize)]
pub struct ScanReport {
    pub candidates: Vec<ScanCandidate>,
    pub warnings: Vec<String>,
}

fn run_discovery_powershell(scan_dirs: &[String]) -> Result<Discovery, String> {
    let dirs_json = serde_json::to_string(scan_dirs).unwrap_or_else(|_| "[]".to_string());
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$warnings = @()
$completed = 0
$OutputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$results = @()

# 1. Start Menu shortcuts (.lnk)
try {{
$startMenuPaths = @(
    "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
    "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
)
$shell = New-Object -ComObject WScript.Shell
foreach ($sm in $startMenuPaths) {{
    if (Test-Path $sm) {{
        Get-ChildItem -Path $sm -Filter *.lnk -Recurse | ForEach-Object {{
            $sc = $shell.CreateShortcut($_.FullName)
            $target = $sc.TargetPath
            if ($target -and $target.EndsWith('.exe', [System.StringComparison]::OrdinalIgnoreCase)) {{
                $results += [PSCustomObject]@{{
                    name = $_.BaseName
                    path = $target
                    source = "开始菜单"
                    kind_hint = "lnk"
                }}
            }}
        }}
    }}
}}

$completed++
}} catch {{ $warnings += "开始菜单：$($_.Exception.Message)" }}

# 2. Appx / Microsoft Store packages
try {{
Get-AppxPackage | Where-Object {{ $_.Name -match 'Codex|ChatGPT|Claude|Antigravity|Cursor' }} | ForEach-Object {{
    $pkg = $_
    $manifest = Get-AppxPackageManifest $pkg
    $apps = $manifest.Package.Applications.Application
    if ($pkg.Name -eq 'Claude') {{
        $apps = $apps | Where-Object {{ $_.Id -eq 'Claude' }}
    }} elseif ($pkg.Name -eq 'OpenAI.Codex') {{
        $apps = $apps | Where-Object {{ $_.Id -eq 'App' }}
    }}
    $appId = ($apps | Select-Object -First 1).Id
    if ($appId) {{
        $results += [PSCustomObject]@{{
            name = $pkg.Name
            path = "shell:AppsFolder\$($pkg.PackageFamilyName)!$appId"
            source = "Microsoft Store"
            kind_hint = "appx"
        }}
    }}
}}

$completed++
}} catch {{ $warnings += "Microsoft Store：$($_.Exception.Message)" }}

# 3. CLI commands in PATH
try {{
$cliNames = @('claude', 'agy', 'codex', 'gemini', 'opencode', 'aider', 'goose', 'qwen', 'ollama', 'openclaw', 'cc-switch', 'ccswitch', 'magpie')
foreach ($cmdName in $cliNames) {{
    $cmd = Get-Command $cmdName -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source) {{
        $results += [PSCustomObject]@{{
            name = $cmdName
            path = $cmd.Source
            source = "系统 PATH"
            kind_hint = "cli"
        }}
    }}
}}

$completed++
}} catch {{ $warnings += "系统 PATH：$($_.Exception.Message)" }}

# 4. Custom & Program directories (depth 2)
$scanDirs = ConvertFrom-Json '{dirs_json}'
foreach ($dir in $scanDirs) {{
    try {{
    if ($dir -and (Test-Path -LiteralPath $dir)) {{
        @((Get-Item -LiteralPath $dir)) + @(Get-ChildItem -LiteralPath $dir -Directory) | ForEach-Object {{
            $sub = $_.FullName
            try {{ Get-ChildItem -LiteralPath $sub -Filter *.exe -File | ForEach-Object {{
                $results += [PSCustomObject]@{{
                    name = $_.BaseName
                    path = $_.FullName
                    source = "扫描目录"
                    kind_hint = "dir"
                }}
            }} }} catch {{ $warnings += "扫描目录 ${{sub}}：$($_.Exception.Message)" }}
        }}
    }}
    $completed++
    }} catch {{ $warnings += "扫描目录 ${{dir}}：$($_.Exception.Message)" }}
}}

$items = @($results | Where-Object {{
    # The AI router and an unrelated screen scaler are both distributed as Magpie.exe.
    if ([IO.Path]::GetFileName($_.path) -ieq 'magpie.exe') {{
        $info = (Get-Item -LiteralPath $_.path -ErrorAction SilentlyContinue).VersionInfo
        $info.CompanyName -ieq 'magpie' -or $info.LegalCopyright -match 'yetone'
    }} else {{ $true }}
}})
[PSCustomObject]@{{ items=$items; warnings=@($warnings); completed=$completed }} | ConvertTo-Json -Compress -Depth 4
"#,
        dirs_json = dirs_json.replace('\'', "''")
    );

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法运行 PowerShell 扫描：{e}"))?;
    if !output.status.success() {
        return Err(format!(
            "系统扫描失败（{}）：{}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let result: Discovery =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("扫描结果格式无效：{e}"))?;
    if result.completed == 0 {
        return Err(format!(
            "所有扫描来源均失败：{}",
            result.warnings.join("；")
        ));
    }
    Ok(result)
}

pub fn scan_agents(
    scan_dirs: &[String],
    existing_agents: &[AgentEntry],
) -> Result<ScanReport, String> {
    let result = run_discovery_powershell(scan_dirs)?;
    Ok(ScanReport {
        candidates: match_candidates(result.items, existing_agents),
        warnings: result.warnings,
    })
}

fn match_candidates(
    mut raw_items: Vec<RawDiscoveredItem>,
    existing_agents: &[AgentEntry],
) -> Vec<ScanCandidate> {
    // Prefer the version-independent registration when a shortcut or directory points to the same app.
    raw_items.sort_by_key(|item| !item.is_claude_desktop_appx());
    let signatures = builtin_signatures();

    let existing_paths: HashSet<String> = existing_agents
        .iter()
        .map(|a| a.executable_path.to_lowercase())
        .collect();
    let existing_sigs: HashSet<String> = existing_agents
        .iter()
        .filter_map(|a| a.signature_id.clone())
        .collect();

    let mut candidates: Vec<ScanCandidate> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for item in raw_items {
        let lower_path = item.path.to_lowercase();
        let lower_name = item.name.to_lowercase();
        let file_name = std::path::Path::new(&item.path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&item.name)
            .to_lowercase();

        // Match against built-in signatures
        let matched_sig = signatures.iter().find(|sig| {
            if item.kind_hint == "appx" {
                return sig
                    .appx_id
                    .is_some_and(|id| item.path.eq_ignore_ascii_case(id));
            }

            // Special disambiguation: Claude Desktop vs Claude Code CLI
            if sig.id == "claude-desktop" {
                return item.is_claude_desktop_appx()
                    || is_claude_desktop_image(&lower_path)
                    || (item.kind_hint == "lnk"
                        && file_name == "claude.exe"
                        && matches!(lower_name.as_str(), "claude" | "claude desktop"));
            }
            if sig.id == "claude-code" {
                return (file_name == "claude.exe" || lower_name == "claude")
                    && !is_claude_desktop_image(&lower_path)
                    && (item.kind_hint == "cli" || lower_path.contains("claude code"));
            }

            if item.kind_hint == "cli"
                && sig.cli_cmds.iter().any(|cmd| {
                    lower_name == *cmd
                        || file_name == format!("{}.exe", cmd)
                        || file_name == format!("{}.cmd", cmd)
                })
            {
                return true;
            }

            if sig
                .exe_names
                .iter()
                .any(|exe| file_name.eq_ignore_ascii_case(exe))
            {
                if let Some(hint) = sig.path_hint {
                    if lower_path.contains(hint) || lower_name.contains(hint) {
                        return true;
                    }
                } else {
                    return true;
                }
            }

            false
        });

        if let Some(sig) = matched_sig {
            // Skip uninstallers or helper executables
            if lower_name.contains("unins")
                || lower_name.contains("update")
                || lower_name.contains("crash")
            {
                continue;
            }

            let dedup_key = format!("sig:{}", sig.id);
            if seen_keys.contains(&dedup_key) {
                continue;
            }
            seen_keys.insert(dedup_key);

            let already_added =
                existing_sigs.contains(sig.id) || existing_paths.contains(&lower_path);
            let launch_mode = if item.kind_hint == "appx" {
                LaunchMode::Appx
            } else {
                sig.launch_mode.clone()
            };
            let working_dir = if launch_mode == LaunchMode::Appx {
                None
            } else if item.kind_hint == "cli" && sig.kind != crate::models::AgentKind::Router {
                std::env::var("USERPROFILE").ok()
            } else {
                std::path::Path::new(&item.path)
                    .parent()
                    .and_then(|p| p.to_str())
                    .map(|s| s.to_string())
            };

            candidates.push(ScanCandidate {
                signature_id: Some(sig.id.to_string()),
                name: sig.name.to_string(),
                kind: sig.kind.clone(),
                launch_mode,
                executable_path: item.path,
                args: String::new(),
                working_dir,
                process_names: sig.process_names.iter().map(|s| s.to_string()).collect(),
                description: sig.description.to_string(),
                tags: sig.tags.iter().map(|s| s.to_string()).collect(),
                source: item.source,
                already_added,
            });
        }
    }

    candidates.sort_by(|a, b| {
        a.already_added
            .cmp(&b.already_added)
            .then(a.name.cmp(&b.name))
    });
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::CODEX_DESKTOP_APPX;

    fn item(kind: &str, name: &str, path: &str) -> RawDiscoveredItem {
        RawDiscoveredItem {
            name: name.into(),
            path: path.into(),
            source: kind.into(),
            kind_hint: kind.into(),
        }
    }

    #[test]
    fn opencode_desktop_is_distinct_from_cli_and_skips_bundled_helpers() {
        let desktop = r"D:\Apps\Open Code\OpenCode-Desktop.exe";
        let items = || {
            vec![
                item("lnk", "OpenCode", desktop),
                item("dir", "opencode-desktop", desktop),
                item("dir", "opencode-cli", r"D:\Apps\Open Code\opencode-cli.exe"),
                item("dir", "OpenCode", r"D:\Downloads\OpenCode-Setup.exe"),
                item("cli", "opencode", r"C:\bin\opencode.exe"),
            ]
        };
        let mut found = match_candidates(items(), &[]);
        assert_eq!(found.len(), 2);
        let index = found
            .iter()
            .position(|c| c.signature_id.as_deref() == Some("opencode-desktop"))
            .unwrap();
        let ui = found.remove(index);
        assert_eq!(ui.kind, crate::models::AgentKind::Desktop);
        assert_eq!(ui.launch_mode, LaunchMode::Executable);
        assert_eq!(ui.executable_path, desktop);
        assert_eq!(ui.process_names, ["opencode-desktop.exe"]);
        assert_eq!(found[0].signature_id.as_deref(), Some("opencode-cli"));
        assert_eq!(found[0].launch_mode, LaunchMode::CliTerminal);
        let rescanned = match_candidates(items(), &[ui.into()]);
        assert_eq!(rescanned.iter().filter(|c| c.already_added).count(), 1);
        assert_eq!(
            rescanned
                .iter()
                .find(|c| c.already_added)
                .unwrap()
                .executable_path,
            desktop
        );
    }

    #[test]
    #[ignore = "requires an installed OpenCode desktop shortcut"]
    fn local_opencode_desktop() {
        let report = scan_agents(&[], &[]).unwrap();
        let ui = report
            .candidates
            .into_iter()
            .find(|c| c.signature_id.as_deref() == Some("opencode-desktop"))
            .unwrap();
        assert_eq!(ui.launch_mode, LaunchMode::Executable);
        assert!(std::path::Path::new(&ui.executable_path).is_file());
        println!("{} | {} | {}", ui.name, ui.source, ui.executable_path);
    }

    #[test]
    fn claude_registration_wins_over_shortcuts_and_scanned_exes() {
        let image =
            r"C:\Program Files\WindowsApps\Claude_18.35363.2.0_x64__pzs8sxrjxfjjc\app\Claude.exe";
        let entries = match_candidates(
            vec![
                item("lnk", "Claude", image),
                item("dir", "Claude", image),
                item("appx", "Claude", CLAUDE_DESKTOP_APPX),
                item("cli", "claude", r"D:\Tools\ClaudeCode\claude.exe"),
            ],
            &[],
        );
        assert_eq!(entries.len(), 2);
        let desktop = entries
            .iter()
            .find(|e| e.launch_mode == LaunchMode::Appx)
            .unwrap();
        assert_eq!(desktop.signature_id.as_deref(), Some("claude-desktop"));
        assert_eq!(desktop.executable_path, CLAUDE_DESKTOP_APPX);
        assert_eq!(desktop.working_dir, None);
        assert!(entries
            .iter()
            .any(|e| e.signature_id.as_deref() == Some("claude-code")
                && e.launch_mode == LaunchMode::CliTerminal));
    }

    #[test]
    fn desktop_exe_still_works_without_a_registration() {
        for image in [
            r"C:\Users\TestUser\AppData\Local\AnthropicClaude\app-1.2.3\claude.exe",
            r"D:\WindowsApps\Claude_21.0.0.0_arm64__pzs8sxrjxfjjc\app\Claude.exe",
        ] {
            let entries = match_candidates(vec![item("dir", "Claude", image)], &[]);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].signature_id.as_deref(), Some("claude-desktop"));
            assert_eq!(entries[0].launch_mode, LaunchMode::Executable);
        }
    }

    #[test]
    fn doubao_and_both_trae_editions_have_independent_launch_entries() {
        let candidates = match_candidates(
            vec![
                item("lnk", "豆包", r"D:\Apps\Doubao\Doubao.exe"),
                item("dir", "Doubao", r"D:\Apps\Doubao\Doubao.exe"),
                item("dir", "豆包输入法", r"D:\Apps\DoubaoIME\DoubaoIME.exe"),
                item("dir", "豆包", r"D:\Apps\Doubao\app\Doubao_proxy.exe"),
                item("lnk", "Trae", r"C:\Editors\Trae\Trae.exe"),
                item("lnk", "TRAE CN", r"C:\Editors\Trae CN\Trae CN.exe"),
            ],
            &[],
        );
        let ids: HashSet<_> = candidates
            .iter()
            .filter_map(|c| c.signature_id.as_deref())
            .collect();
        assert_eq!(ids, HashSet::from(["doubao", "trae-cn", "trae"]));
        assert_eq!(candidates.len(), 3);
        assert!(candidates
            .iter()
            .all(|c| c.launch_mode == LaunchMode::Executable));
    }

    #[test]
    #[ignore = "read-only smoke check on a machine with WorkBuddy, DeepSeek Harness, Doubao and TRAE CN installed"]
    fn local_windows_app_discovery() {
        let config: crate::models::LauncherConfig =
            serde_json::from_reader(std::fs::File::open(crate::storage::config_path()).unwrap())
                .unwrap();
        let apps = scan_agents(&config.scan_dirs, &config.agents).unwrap();
        for id in ["workbuddy", "deepseek-harness", "doubao", "trae-cn"] {
            let app = apps
                .candidates
                .iter()
                .find(|c| c.signature_id.as_deref() == Some(id))
                .unwrap();
            assert!(std::path::Path::new(&app.executable_path).is_file());
            println!("{} | {} | {}", app.name, app.source, app.executable_path);
        }
    }

    #[test]
    fn excludes_package_helpers_and_other_publishers() {
        let entries = match_candidates(
            vec![
                item(
                    "appx",
                    "Claude",
                    r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!SshProxy",
                ),
                item("appx", "Claude", r"shell:AppsFolder\Claude_other!Claude"),
                item(
                    "dir",
                    "Claude",
                    r"C:\WindowsApps\Claude_21_x64__other\app\Claude.exe",
                ),
                item(
                    "dir",
                    "Claude",
                    r"C:\WindowsApps\Claude_21_x64__pzs8sxrjxfjjc\app\resources\claude.exe",
                ),
            ],
            &[],
        );
        assert!(entries.is_empty());
    }

    #[test]
    fn clash_filename_variants_and_only_the_codex_ui_registration_match() {
        for file in ["Clash Verge.exe", "CLASH VERGE.EXE", "clash-verge.exe"] {
            let entries =
                match_candidates(vec![item("dir", file, &format!(r"D:\Tools\{file}"))], &[]);
            assert_eq!(entries[0].signature_id.as_deref(), Some("clash-verge"));
        }
        let entries = match_candidates(
            vec![
                item(
                    "appx",
                    "OpenAI.CodexPrimaryRuntime",
                    r"shell:AppsFolder\OpenAI.CodexPrimaryRuntime_123!App",
                ),
                item("appx", "Codex", CODEX_DESKTOP_APPX),
            ],
            &[],
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].executable_path, CODEX_DESKTOP_APPX);
    }
}
