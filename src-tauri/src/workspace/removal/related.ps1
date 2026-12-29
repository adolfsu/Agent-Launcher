$exe=$inputData.exe
$dir=$inputData.dir.TrimEnd('\')+'\'
$links=@(); $startup=@(); $tasks=@(); $services=@(); $warnings=@()
function Local-Image([string]$s) {
  if ($s -match '^"([^"]+\.exe)"(?:\s|$)') { $s=$Matches[1] }
  elseif ($s -match '^([^\s"]+\.exe)(?:\s|$)') { $s=$Matches[1] }
  elseif (!$s.EndsWith('.exe',[StringComparison]::OrdinalIgnoreCase)) {return}
  if ($s.StartsWith($dir,[StringComparison]::OrdinalIgnoreCase) -and [IO.Path]::GetFullPath($s) -eq $s) {return $s}
}
try {
  $shell=New-Object -ComObject WScript.Shell
  $roots=@('DesktopDirectory','CommonDesktopDirectory','Programs','CommonPrograms')
  foreach ($root in $roots) {
    $p=[Environment]::GetFolderPath($root)
    if (!$p -or !(Test-Path -LiteralPath $p)) { continue }
    $recursive=$root.EndsWith('Programs')
    foreach ($link in (Get-ChildItem -LiteralPath $p -Recurse:$recursive -File -Filter *.lnk -ErrorAction SilentlyContinue)) {
      try {
        $sc=$shell.CreateShortcut($link.FullName)
        if ($sc.TargetPath -eq $exe -or ($inputData.uninstaller -and $sc.TargetPath -eq $inputData.uninstaller)) {
          $links+=@{path=$link.FullName; target=$sc.TargetPath; args=$sc.Arguments; stamp=[string]$link.LastWriteTimeUtc.Ticks}
        }
      } catch {}
    }
  }
} catch { $warnings+='部分桌面或开始菜单快捷方式无法核对' }
foreach ($path in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Run','HKLM:\Software\Microsoft\Windows\CurrentVersion\Run','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run')) {
  try {
    if (!(Test-Path -LiteralPath $path)) {continue}
    $key=Get-Item -LiteralPath $path
    foreach ($name in $key.GetValueNames()) {
      if ($key.GetValueKind($name) -ne 'String') {continue}
      $value=[string]$key.GetValue($name)
      if ((Local-Image $value) -eq $exe) { $startup+=@{key=$key.Name;name=$name;value=$value} }
    }
  } catch { $warnings+='部分启动项无法核对' }
}
try {
  foreach ($t in (Get-ScheduledTask -ErrorAction Stop)) {
    if ($t.TaskPath -like '\Microsoft\*') {continue}
    foreach ($action in $t.Actions) {
      $image=Local-Image ([string]$action.Execute).Trim('"')
      if ($image) {
        $tasks+=@{name=$t.TaskName;path=$t.TaskPath;image=$image;single=($t.Actions.Count -eq 1);args=[string]$action.Arguments}
      }
    }
  }
} catch { $warnings+='计划任务无法完整核对，已跳过' }
try {
  foreach ($s in (Get-CimInstance Win32_Service -ErrorAction Stop)) {
    $image=Local-Image $s.PathName
    if ($image) {
      $services+=@{name=$s.Name;image=$image;value=$s.PathName;own=($s.ServiceType -eq 'Own Process')}
    }
  }
} catch { $warnings+='服务无法完整核对，已跳过' }
[PSCustomObject]@{links=$links;startup=$startup;services=$services;tasks=$tasks;warnings=$warnings} | ConvertTo-Json -Compress -Depth 5
