use crate::models::{AgentEntry, ScanCandidate};
use crate::registry::builtin_signatures;
use serde::Deserialize;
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

fn run_discovery_powershell(scan_dirs: &[String]) -> Vec<RawDiscoveredItem> {
    let dirs_json = serde_json::to_string(scan_dirs).unwrap_or_else(|_| "[]".to_string());
    let script = format!(
        r#"
$ErrorActionPreference = 'SilentlyContinue'
$OutputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$results = @()

# 1. Start Menu shortcuts (.lnk)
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

# 2. Appx / Microsoft Store packages
Get-AppxPackage | Where-Object {{ $_.Name -match 'Codex|ChatGPT|Claude|Antigravity|Cursor' }} | ForEach-Object {{
    $pkg = $_
    $manifest = Get-AppxPackageManifest $pkg
    $appId = ($manifest.Package.Applications.Application | Select-Object -First 1).Id
    if ($appId) {{
        $results += [PSCustomObject]@{{
            name = $pkg.Name
            path = "shell:AppsFolder\$($pkg.PackageFamilyName)!$appId"
            source = "Microsoft Store"
            kind_hint = "appx"
        }}
    }}
}}

# 3. CLI commands in PATH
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

# 4. Custom & Program directories (depth 2)
$scanDirs = ConvertFrom-Json '{dirs_json}'
foreach ($dir in $scanDirs) {{
    if ($dir -and (Test-Path $dir)) {{
        @((Get-Item -LiteralPath $dir)) + @(Get-ChildItem -LiteralPath $dir -Directory) | ForEach-Object {{
            $sub = $_.FullName
            Get-ChildItem -Path $sub -Filter *.exe -File -ErrorAction SilentlyContinue | ForEach-Object {{
                $results += [PSCustomObject]@{{
                    name = $_.BaseName
                    path = $_.FullName
                    source = "扫描目录"
                    kind_hint = "dir"
                }}
            }}
        }}
    }}
}}

$results | Where-Object {{
    # The AI router and an unrelated screen scaler are both distributed as Magpie.exe.
    if ([IO.Path]::GetFileName($_.path) -ieq 'magpie.exe') {{
        $info = (Get-Item -LiteralPath $_.path).VersionInfo
        $info.CompanyName -ieq 'magpie' -or $info.LegalCopyright -match 'yetone'
    }} else {{ $true }}
}} | ConvertTo-Json -Compress -Depth 3
"#,
        dirs_json = dirs_json.replace('\'', "''")
    );

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if stdout.is_empty() {
        return Vec::new();
    }
    if stdout.starts_with('[') {
        serde_json::from_str::<Vec<RawDiscoveredItem>>(&stdout).unwrap_or_default()
    } else if stdout.starts_with('{') {
        serde_json::from_str::<RawDiscoveredItem>(&stdout)
            .map(|item| vec![item])
            .unwrap_or_default()
    } else {
        Vec::new()
    }
}

pub fn scan_agents(scan_dirs: &[String], existing_agents: &[AgentEntry]) -> Vec<ScanCandidate> {
    let raw_items = run_discovery_powershell(scan_dirs);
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
            if let Some(prefix) = sig.appx_prefix {
                if item.kind_hint == "appx"
                    && lower_path.contains(&prefix.to_lowercase())
                {
                    return true;
                }
            }

            // Special disambiguation: Claude Desktop vs Claude Code CLI
            if sig.id == "claude-desktop" {
                return file_name == "claude.exe"
                    && (lower_path.contains("anthropicclaude") || item.kind_hint == "lnk");
            }
            if sig.id == "claude-code" {
                return (file_name == "claude.exe" || lower_name == "claude")
                    && !lower_path.contains("anthropicclaude")
                    && (item.kind_hint == "cli" || lower_path.contains("claude code"));
            }

            if item.kind_hint == "cli"
                && sig
                    .cli_cmds
                    .iter()
                    .any(|cmd| lower_name == *cmd || file_name == format!("{}.exe", cmd) || file_name == format!("{}.cmd", cmd))
            {
                return true;
            }

            if sig.exe_names.iter().any(|exe| file_name == *exe) {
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
            if lower_name.contains("unins") || lower_name.contains("update") || lower_name.contains("crash") {
                continue;
            }

            let dedup_key = format!("sig:{}", sig.id);
            if seen_keys.contains(&dedup_key) {
                continue;
            }
            seen_keys.insert(dedup_key);

            let already_added = existing_sigs.contains(sig.id) || existing_paths.contains(&lower_path);
            let working_dir = if item.kind_hint == "cli" && sig.kind != crate::models::AgentKind::Router {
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
                launch_mode: sig.launch_mode.clone(),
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

    candidates.sort_by(|a, b| a.already_added.cmp(&b.already_added).then(a.name.cmp(&b.name)));
    candidates
}
