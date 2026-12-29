$entries = @()
foreach ($key in @(
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
  'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
  'HKCU:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
)) {
  if (!(Test-Path -LiteralPath $key)) { continue }
  foreach ($row in (Get-ChildItem -LiteralPath $key)) {
    $name = [string]$row.GetValue('DisplayName')
    $icon = ([string]$row.GetValue('DisplayIcon') -replace ',\s*-?\d+\s*$','').Trim().Trim('"')
    $install = ([string]$row.GetValue('InstallLocation')).Trim().Trim('"').TrimEnd('\')
    $cmd = [string]$row.GetValue('UninstallString')
    if ($name -or $icon -or $install -or $cmd) {
      $entries += [PSCustomObject]@{
        key=$row.Name; name=$name; publisher=[string]$row.GetValue('Publisher')
        version=[string]$row.GetValue('DisplayVersion'); icon=$icon; install=$install; cmd=$cmd
        protected=[bool]($row.GetValue('SystemComponent') -or $row.GetValue('ParentKeyName') -or $row.GetValue('NoRemove') -or $row.GetValue('ReleaseType'))
      }
    }
  }
}
ConvertTo-Json -InputObject $entries -Compress
