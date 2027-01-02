$ErrorActionPreference = 'Stop'
$OutputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$items = @(); $warnings = @()
function Add-Item($name, $path, $publisher, $version, $source, $arguments='', $linkPath=$null) {
  if ($name -and $path -match '^[A-Za-z]:[\\].+\.exe$' -and (Test-Path -LiteralPath $path -PathType Leaf)) {
    $script:items += [PSCustomObject]@{ link=$linkPath; args=[string]$arguments; name=[string]$name; path=[string]$path; publisher=if($publisher){[string]$publisher}else{$null}; version=if($version){[string]$version}else{$null}; source=[string]$source }
  }
}
if ($env:NOVA_LINKS) {
  $shell = New-Object -ComObject WScript.Shell
  foreach ($link in (ConvertFrom-Json $env:NOVA_LINKS)) {
    try {
      $sc = $shell.CreateShortcut($link)
      Add-Item ([IO.Path]::GetFileNameWithoutExtension($link)) $sc.TargetPath $null $null '开始菜单' $sc.Arguments $link
    } catch { $warnings += '部分开始菜单快捷方式暂时无法读取' }
  }
} else {
try {
  $shell = New-Object -ComObject WScript.Shell
  foreach ($root in @("$env:APPDATA\Microsoft\Windows\Start Menu\Programs", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs")) {
    if (Test-Path -LiteralPath $root) {
      Get-ChildItem -LiteralPath $root -Filter *.lnk -File -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
        try { $sc=$shell.CreateShortcut($_.FullName); Add-Item $_.BaseName $sc.TargetPath $null $null '开始菜单' $sc.Arguments $_.FullName } catch { $warnings += '部分开始菜单快捷方式暂时无法读取' }
      }
    }
  }
} catch { $warnings += "开始菜单：$($_.Exception.Message)" }
try {
  (New-Object -ComObject Shell.Application).Namespace('shell:AppsFolder').Items() | ForEach-Object {
    if ($_.Path -match '^[\w.-]+![\w.-]+$') { $items += [PSCustomObject]@{name=$_.Name;path=('shell:AppsFolder\'+$_.Path);source='AppsFolder'} }
    else { Add-Item $_.Name $_.Path $null $null 'AppsFolder' }
  }
} catch { $warnings += "AppsFolder：$($_.Exception.Message)" }
foreach ($key in @(
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
)) {
  try {
    Get-ItemProperty -Path $key -ErrorAction SilentlyContinue | ForEach-Object {
      $runtime = $_.DisplayName -match 'WebView2 Runtime|Visual C\+\+.*Redistributable|\.NET (Desktop )?Runtime|Windows Desktop Runtime'
      if ($_.DisplayName -and ($runtime -or !$_.SystemComponent) -and !$_.ReleaseType -and !$_.ParentKeyName) {
        $icon = [string]$_.DisplayIcon
        if ($icon) { $icon = ($icon -replace '^\s*"([^"]+)".*','$1') -replace ',\d+$','' }
        if ($runtime -and (!$icon -or $icon -notmatch '\.exe$' -or !(Test-Path -LiteralPath $icon -PathType Leaf))) {
          $items += [PSCustomObject]@{name=$_.DisplayName;path=('component:'+$_.PSPath);source='卸载注册表';publisher=$_.Publisher;version=$_.DisplayVersion}
        } elseif ($icon -and (Test-Path -LiteralPath $icon -PathType Leaf)) { Add-Item $_.DisplayName $icon $_.Publisher $_.DisplayVersion '卸载注册表' }

      }
    }
  } catch { $warnings += "卸载注册表：$($_.Exception.Message)" }
}
foreach ($key in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\*','HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\*')) {
  try { Get-ItemProperty -Path $key -ErrorAction SilentlyContinue | ForEach-Object { $path=[string]$_.'(default)'; if($path){ Add-Item (Split-Path $_.PSPath -Leaf) $path $null $null 'App Paths' } } } catch { $warnings += "App Paths：$($_.Exception.Message)" }
}
}
[PSCustomObject]@{ items=@($items); warnings=@($warnings) } | ConvertTo-Json -Compress -Depth 4