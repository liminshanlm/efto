# ASCII only. Bind local install provenance to the exact shipped executable bytes.
param([Parameter(Mandatory=$true)][string]$Root,
      [ValidateSet('nsis','portable-zip')][string]$Format = 'nsis',
      [ValidateSet('currentUser','perMachine','portable')][string]$Scope = 'currentUser',
      [string]$Version = '')
$ErrorActionPreference = 'Stop'
$exe = Join-Path $Root 'efto.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw 'efto.exe not found' }
if (-not $Version) { $Version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion }
if ($Version -match '^v') { $Version = $Version.Substring(1) }
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw ('invalid application version: ' + $Version) }
$sha = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
$receipt = [ordered]@{ format = $Format; scope = $Scope; version = $Version; sha256 = $sha }
$json = $receipt | ConvertTo-Json
$dest = Join-Path $Root '.efto-updater-receipt.json'
[System.IO.File]::WriteAllText($dest, $json, (New-Object System.Text.UTF8Encoding($false)))
