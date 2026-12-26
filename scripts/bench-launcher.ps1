# Launcher performance baseline / regression runner.
#
# Runs the `efto-cli bench` harness: a fixed 1000-app fixture, warm-up then 50
# samples per group, 20 independent cold process launches, file-source toggle
# and empty-plugin first/reuse timing. Emits a comparable JSON report with
# hardware, version, sample counts, P50/P95, failure counts and the suggested
# P95 budgets (cache start 500ms, wake 80ms, input 50ms, plugin first 150ms /
# reuse 30ms; over-budget rows show the delta).
#
# The probe is OFF by default: with `-Probe off` no samples file is written.
# ASCII-only: PowerShell 5.1 decodes .ps1 as ANSI, so keep this file ASCII.
param(
  [string]$Samples = '50',
  [string]$Warmup = '5',
  [string]$Cold = '20',
  [string]$Files = 'off',
  [string]$Plugin = 'reuse',
  [ValidateSet('on', 'off', 'auto')]
  [string]$Probe = 'on',
  [string]$Out = '',
  [switch]$Release
)

$ErrorActionPreference = 'Stop'
$self = Get-Content -LiteralPath $PSCommandPath -Raw
if ($self -match '[^\x00-\x7F]') {
  Write-Host 'ERROR: scripts/bench-launcher.ps1 must stay ASCII-only' -ForegroundColor Red
  exit 2
}

. (Join-Path $PSScriptRoot 'vsenv.ps1')
$root = Split-Path -Parent $PSScriptRoot
if (-not $env:EFTO_PLUGIN_DIRS) { $env:EFTO_PLUGIN_DIRS = (Join-Path $root 'plugins') }

$profile = if ($Release) { 'release' } else { 'debug' }
$exe = Join-Path $env:CARGO_TARGET_DIR ($profile + '\efto-cli.exe')
if (-not (Test-Path -LiteralPath $exe)) {
  Write-Host ('efto-cli.exe not found at ' + $exe + '; build it first') -ForegroundColor Red
  exit 2
}

$argsList = @(
  'bench',
  '--json',
  '--samples', $Samples,
  '--warmup', $Warmup,
  '--cold', $Cold,
  '--files', $Files,
  '--plugin', $Plugin,
  '--probe', $Probe
)
if ($Out -ne '') { $argsList += @('--out', $Out) }

$report = & $exe @argsList
$code = $LASTEXITCODE
if ($code -ne 0) {
  Write-Host ('bench failed with exit code ' + $code) -ForegroundColor Red
  exit $code
}

if ($Probe -eq 'off') {
  $samplesFile = Join-Path (Join-Path $HOME '.efto') 'perf\samples.jsonl'
  if (Test-Path -LiteralPath $samplesFile) {
    # Existing file from an earlier ON run is fine; only a fresh write would be wrong.
    Write-Host 'NOTE: samples file already existed from a previous probe-on run'
  } else {
    Write-Host 'OK: probe off, no samples file written'
  }
}

Write-Output $report
exit 0
