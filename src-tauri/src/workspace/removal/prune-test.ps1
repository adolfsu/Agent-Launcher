$ErrorActionPreference = 'Stop'
$root = $env:LAUNCHER_FIXTURE
$image = Join-Path $root 'missing.exe'
$taskFixture = @{ single=$true; name='Sample'; path='\'; image=$image; args='' }
$serviceFixture = @{ own=$true; name='Sample'; image=$image; value=$image }
$inputData = @{ exe=$image; prefix='sample'; backup=$root; before=@{ tasks=@($taskFixture); services=@($serviceFixture) } }
function Get-ScheduledTask { @{State='Ready'; Actions=@(@{ Execute=$image; Arguments='' })} }
function Export-ScheduledTask { if (!$failBackup) { '<task />' } }
function Disable-ScheduledTask { $events.Add('disable') }
function Unregister-ScheduledTask { $events.Add('unregister'); throw 'denied' }
function Enable-ScheduledTask { $events.Add('enable') }
function Get-Service { @{ Status='Stopped'; DependentServices=@(); StartType='Manual' } }
function Get-Item($LiteralPath) {
  if ($LiteralPath -like 'Registry::*') {
    $key = [PSCustomObject]@{ Type=16; ImagePath=$image; Start=3 }
    $key | Add-Member ScriptMethod GetValue { param($name) $this.$name }
    return $key
  }
  Microsoft.PowerShell.Management\Get-Item -LiteralPath $LiteralPath
}
function Set-Service($InputObject, $StartupType) { $events.Add($StartupType) }
function Mock-Export($verb, $key, $file) {
  if ($failBackup) { throw 'backup denied' }
  [IO.File]::WriteAllText($file, ('fixture' * 16))
  $script:LASTEXITCODE = 0
}
function Mock-Delete { $events.Add('delete'); $script:LASTEXITCODE = 5 }
foreach ($failBackup in @($true, $false)) {
  $events = [Collections.Generic.List[string]]::new()
  $result = & {
    # PRUNE
  } | ConvertFrom-Json
  $expected = if ($failBackup) { '' } else { 'disable,unregister,enable,Disabled,delete,Manual' }
  if ($result.cleaned -ne 0 -or $result.warnings.Count -ne 2 -or ($events -join ',') -cne $expected) {
    throw "Unexpected recovery sequence $events"
  }
}
