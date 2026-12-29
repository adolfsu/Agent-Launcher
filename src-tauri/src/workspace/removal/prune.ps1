# Only consume the backend snapshot. Re-check every value before exporting and again before removal.
$before=$inputData.before
$app=$inputData.app
$folder=$inputData.backup
$prefix=$inputData.prefix
$warnings=@(); $count=0
function Export-Key([string]$key,[string]$target) {
  & "$env:SystemRoot\System32\reg.exe" export $key $target | Out-Null
  if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $target -PathType Leaf) -or (Get-Item -LiteralPath $target).Length -lt 64) {throw '注册表备份未通过验证'}
}
function Reg-Quote([string]$s) {
  if ($s -match '[\x00-\x1f]') {throw '无法安全导出该值'}
  return '"'+$s.Replace('\','\\').Replace('"','\"')+'"'
}
function Matches-App($k) {
  return (!$k.GetValue('SystemComponent') -and !$k.GetValue('NoRemove') -and !$k.GetValue('ParentKeyName') -and !$k.GetValue('ReleaseType') -and $k.SubKeyCount -eq 0 -and $k.GetValue('DisplayName') -eq $app.name -and
    [string]$k.GetValue('Publisher') -eq $app.publisher -and [string]$k.GetValue('DisplayVersion') -eq $app.version -and
    [string]$k.GetValue('UninstallString') -ceq $app.cmd -and
    ([string]$k.GetValue('InstallLocation')).Trim().Trim('"').TrimEnd('\') -eq $app.install -and
    ([string]$k.GetValue('DisplayIcon') -replace ',\s*-?\d+\s*$','').Trim().Trim('"') -eq $app.icon)
}
if (Test-Path -LiteralPath $inputData.exe) {throw '主程序已重新出现，停止清理'}
if ($inputData.removeKey -and $app.key -match '^HKEY_(CURRENT_USER|LOCAL_MACHINE)\\Software\\(WOW6432Node\\)?Microsoft\\Windows\\CurrentVersion\\Uninstall\\[^\\]+$') {
  try {
    $path='Registry::'+$app.key
    if (Test-Path -LiteralPath $path) {
      if (!(Matches-App (Get-Item -LiteralPath $path))) {throw '卸载登记已变化'}
      Export-Key $app.key (Join-Path $folder ($prefix+'-uninstall.reg'))
      if (!(Matches-App (Get-Item -LiteralPath $path))) {throw '卸载登记已变化'}
      Remove-Item -LiteralPath $path -Confirm:$false
      $count++
    }
  } catch { $warnings+=('卸载登记已保留。'+$_.Exception.Message) }
}
foreach ($s in $before.startup) {
  try {
    $path='Registry::'+$s.key
    $k=Get-Item -LiteralPath $path
    if ($null -eq $k.GetValue($s.name)) {continue}
    if (!$s.name -or $k.GetValueKind($s.name) -ne 'String' -or $k.GetValue($s.name) -cne $s.value) {throw '启动项已变化'}
    $target=Join-Path $folder ($prefix+'-startup-'+$count+'.reg')
    $text="Windows Registry Editor Version 5.00"+[Environment]::NewLine+[Environment]::NewLine+'['+$s.key+']'+[Environment]::NewLine+(Reg-Quote $s.name)+'='+(Reg-Quote $s.value)+[Environment]::NewLine
    [IO.File]::WriteAllText($target,$text,[Text.Encoding]::Unicode)
    if ([IO.File]::ReadAllText($target) -cne $text -or $k.GetValue($s.name) -cne $s.value) {throw '启动项备份失败'}
    $writable=if ($s.key.StartsWith('HKEY_CURRENT_USER\')) {[Microsoft.Win32.Registry]::CurrentUser} else {[Microsoft.Win32.Registry]::LocalMachine}
    $sub=$writable.OpenSubKey($s.key.Substring($s.key.IndexOf('\')+1),$true)
    try {
      if ($sub.GetValue($s.name) -cne $s.value) {throw '启动项已变化'}
      $sub.DeleteValue($s.name)
      $count++
    } finally {if ($sub) {$sub.Close()}}
  } catch { $warnings+='启动项未清理，可能已变化或缺少权限' }
}
foreach ($t in $before.tasks) {
  try {
    if (!$t.single -or (Test-Path -LiteralPath $t.image) -or $t.name -match '[*?\[\]]' -or $t.path -match '[*?\[\]]') {throw '不是独占任务'}
    $task=Get-ScheduledTask -TaskName $t.name -TaskPath $t.path -ErrorAction SilentlyContinue
    if (!$task) {continue}
    if ($task.State -eq 'Running' -or $task.Actions.Count -ne 1 -or ([string]$task.Actions[0].Execute).Trim('"') -ne $t.image -or [string]$task.Actions[0].Arguments -cne $t.args) {throw '任务变化'}
    $xml=Export-ScheduledTask -InputObject $task
    $target=Join-Path $folder ($prefix+'-task-'+$count+'.xml')
    [IO.File]::WriteAllText($target,$xml,[Text.Encoding]::Unicode)
    if (!$xml -or [IO.File]::ReadAllText($target) -cne $xml) {throw '备份失败'}
    $enabled=$task.State -ne 'Disabled'
    Disable-ScheduledTask -InputObject $task | Out-Null
    try {Unregister-ScheduledTask -InputObject $task -Confirm:$false; $count++}
    catch {if ($enabled) {Enable-ScheduledTask -InputObject $task | Out-Null}; throw}
  } catch { $warnings+='有计划任务未清理' }
}
foreach ($s in $before.services) {
  try {
    if (!$s.own -or (Test-Path -LiteralPath $s.image) -or $s.name -notmatch '^[\w. -]+$') {throw '不是独占服务'}
    $service=Get-Service -Name $s.name -ErrorAction SilentlyContinue
    if (!$service) {continue}
    $key='HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\'+$s.name
    $k=Get-Item -LiteralPath ('Registry::'+$key)
    if ($service.Status -ne 'Stopped' -or $service.DependentServices.Count -or $k.GetValue('Type') -ne 16 -or $k.GetValue('ImagePath') -cne $s.value -or $k.GetValue('Start') -lt 2) {throw '受保护服务'}
    Export-Key $key (Join-Path $folder ($prefix+'-service-'+$count+'.reg'))
    $start=$service.StartType
    Set-Service -InputObject $service -StartupType Disabled
    & "$env:SystemRoot\System32\sc.exe" delete $s.name | Out-Null
    if ($LASTEXITCODE -ne 0) {Set-Service -InputObject $service -StartupType $start; throw '无法移除'}
    $count++
  } catch { $warnings+='有服务未清理' }
}
[PSCustomObject]@{cleaned=$count;warnings=$warnings} | ConvertTo-Json -Compress
