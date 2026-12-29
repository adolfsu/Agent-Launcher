# Only exact, user-local product keys known before uninstall. Never enumerate a hive by name.
$plan=$inputData.plan
$product=[string]$plan.reg.name
$vendor=[string]$plan.reg.publisher
$items=@()
if (!$plan.private_data -or !$product -or !$vendor -or
    $product -notmatch '^[\p{L}\p{N} _.()-]{3,80}$' -or $vendor -notmatch '^[\p{L}\p{N} _.(),-]{2,100}$' -or
    $product -match '^(Microsoft|Classes|Policies|Windows|Clients|RegisteredApplications|WOW6432Node|Environment|AppData|Software)$' -or
    $vendor -match '^(Microsoft|Classes|Policies|Windows|Clients|WOW6432Node)$') {
  '[]'
  return
}
$paths=@("HKEY_CURRENT_USER\Software\$vendor\$product")
if ($vendor -ne $product) { $paths+="HKEY_CURRENT_USER\Software\$product" }
function Read-Identity($key) {
  $k=Get-Item -LiteralPath ('Registry::'+$key)
  $folder=[string]$k.GetValue('InstallLocation')
  $exe=[string]$k.GetValue('ExePath')
  $verified=($k.SubKeyCount -eq 0 -and $folder.TrimEnd('\') -eq $plan.dir -and $exe -eq $plan.exe)
  [PSCustomObject]@{key=$key;folder=$folder;exe=$exe;verified=$verified;values=$k.ValueCount}
}
foreach ($path in $paths) {
  if ($inputData.expected -and $path -ne $inputData.expected.key) {continue}
  if (!(Test-Path -LiteralPath ('Registry::'+$path))) {continue}
  $row=Read-Identity $path
  if (!$inputData.backup) { $items+=$row; continue }
  if (!$row.verified -or $row.values -ne $inputData.expected.values -or (Test-Path -LiteralPath $plan.exe)) {throw '已变化或缺少证据'}
  & "$env:SystemRoot\System32\reg.exe" export $path $inputData.backup | Out-Null
  if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath $inputData.backup).Length -lt 64 -or !(Read-Identity $path).verified) {throw '无法确认备份或身份'}
  Remove-Item -LiteralPath ('Registry::'+$path) -Confirm:$false
  'true'
  return
}
ConvertTo-Json -InputObject $items -Compress -Depth 3
