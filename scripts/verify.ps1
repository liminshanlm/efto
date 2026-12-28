# End-to-end verification without a GUI, driving `efto-cli`.
#
# ASCII-ONLY by convention: Windows PowerShell 5.1 decodes .ps1 as ANSI (GBK on
# zh-CN), so non-ASCII literals silently corrupt string terminators and later
# statements break in confusing ways. Keep this file ASCII; the CJK test input is
# built from code points below.
$ErrorActionPreference = 'Stop'
# Self-guard: PowerShell 5.1 decodes .ps1 as ANSI, so a non-ASCII byte in this
# file can swallow a newline and null out a later variable -- which previously
# produced very confusing failures here. Fail loudly instead.
$self = Get-Content -LiteralPath $PSCommandPath -Raw
if ($self -match '[^\x00-\x7F]') {
  Write-Host 'ERROR: scripts/verify.ps1 must stay ASCII-only (see header comment)' -ForegroundColor Red
  exit 2
}

# Byte-level audit of every sibling .ps1, not just this one. Checking only ourselves
# left a hole: a Chinese comment added to vsenv.ps1 (dot-sourced by everything here)
# would mangle that file silently while this script still passed. Bytes, not decoded
# text, so the audit does not depend on how PowerShell chose to read them.
foreach ($ps in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
  $bytes = [System.IO.File]::ReadAllBytes($ps.FullName)
  $bad = 0
  for ($i = 0; $i -lt $bytes.Length; $i++) { if ($bytes[$i] -gt 0x7F) { $bad++ } }
  if ($bad -gt 0) {
    Write-Host ('ERROR: {0} has {1} non-ASCII byte(s); keep every .ps1 ASCII-only' -f $ps.Name, $bad) -ForegroundColor Red
    exit 2
  }
}
. (Join-Path $PSScriptRoot 'vsenv.ps1')

$root = Split-Path -Parent $PSScriptRoot
if (-not $env:EFTO_PLUGIN_DIRS) { $env:EFTO_PLUGIN_DIRS = (Join-Path $root 'plugins') }
$exe = Join-Path $env:CARGO_TARGET_DIR 'debug\efto-cli.exe'
$work = Join-Path $root 'target\verify-tmp'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$fail = 0

# Plugin smoke test uses a throwaway fixture instead of a repo plugin: a repo
# plugin can be disabled in ~/.efto/settings.json (hello-js was), and the
# registry filters disabled plugins, so that check would go red for a reason
# unrelated to the build. A fixture cannot appear in the user's disabled list.
$smokeDir = Join-Path $work 'smoke-plugin'
New-Item -ItemType Directory -Force -Path $smokeDir | Out-Null
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText(
  (Join-Path $smokeDir 'efto-plugin.json'),
  '{"name":"verify-smoke","version":"0.0.1","main":"main.js"}',
  $utf8NoBom)
[System.IO.File]::WriteAllText(
  (Join-Path $smokeDir 'main.js'),
  "efto.onPluginEnter(function (info) { var p = String(info.payload || ''); efto.output([{ title: 'verify-smoke', subtitle: p, copy: p }]); });",
  $utf8NoBom)
$env:EFTO_PLUGIN_DIRS = $env:EFTO_PLUGIN_DIRS + ';' + $smokeDir

# "Notepad" in Chinese (U+8BB0 U+4E8B U+672C) from code points;
# "jsb" is its pinyin-initial query and is pure ASCII.
$notepad = [string]::Join('', @([char]0x8BB0, [char]0x4E8B, [char]0x672C))
$jsb = 'jsb'

# Run the CLI capturing stdout+stderr into a file and return the exit code.
# Going through a file (not a PowerShell pipe) avoids two 5.1 traps: stderr
# becoming an ErrorRecord, and a launched GUI child inheriting our console
# handle -- which makes the parent block until that child exits.
function Run([string[]]$cliArgs, [string]$outFile) {
  $line = '"' + $exe + '" ' + ($cliArgs -join ' ') + ' > "' + $outFile + '" 2>&1'
  cmd /c $line | Out-Null
  return $LASTEXITCODE
}

function ReadOut([string]$outFile) {
  # -Encoding UTF8 is required: cli prints UTF-8 JSON (with CJK text), and Windows
  # PowerShell 5.1 otherwise decodes it as ANSI (GBK), which swallows ASCII tokens
  # that follow a CJK run and makes substring assertions fail for the wrong reason.
  if (Test-Path -LiteralPath $outFile) { return [string](Get-Content -LiteralPath $outFile -Raw -Encoding UTF8) }
  return ''
}

function Check($name, [string[]]$cliArgs, [bool]$expectFail = $false) {
  Write-Host "--- $name" -ForegroundColor Cyan
  $f = Join-Path $work 'out.txt'
  $code = Run $cliArgs $f
  $text = ReadOut $f
  if ($text.Trim()) { Write-Host ($text.Trim()) }
  if ($expectFail) {
    if ($code -eq 0) { $script:fail++; Write-Host '  FAIL: expected a non-zero exit code' -ForegroundColor Red }
    else { Write-Host "  OK (exit $code, as expected)" -ForegroundColor Green }
  } elseif ($code -ne 0) {
    $script:fail++; Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  } else {
    Write-Host '  OK' -ForegroundColor Green
  }
  return $text
}

Write-Host '==> build (debug)'
& cargo build -q -p efto-app
if ($LASTEXITCODE -ne 0) { throw 'build failed' }

# Frontend is embedded into the binary at compile time, and its CSS/JS interaction bugs
# (e.g. [hidden] overridden by display:flex swallowing all row clicks) cannot be
# auto-verified through the RayLink session -- so at least guard them statically.
Write-Host '==> frontend guard (node scripts/check-frontend.js)'
node (Join-Path $root 'scripts\check-frontend.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: frontend guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

Write-Host '==> screenshot geometry guard (node scripts/check-shot-geom.js)'
node (Join-Path $root 'scripts\check-shot-geom.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: screenshot geometry guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

Write-Host '==> search query consistency guard (node scripts/check-query-consistency.js)'
node (Join-Path $root 'scripts\check-query-consistency.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: query consistency guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

node (Join-Path $root 'scripts\check-plugin-view.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: plugin view IPC' -ForegroundColor Red }

Write-Host '==> pipeline next-step menu guard (node scripts/check-pipeline-next.js)'
node (Join-Path $root 'scripts\check-pipeline-next.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: pipeline next-step menu guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

Write-Host '==> selection JSON actions guard (node scripts/check-selection-json.js)'
node (Join-Path $root 'scripts\check-selection-json.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: selection JSON actions guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

# i18n: both dictionaries must agree on keys/placeholders, and every key used by
# pages or scripts must exist. Missing keys silently fall back to Chinese at
# runtime, so a static check is the only way to catch drift before release.
Write-Host '==> i18n guard (node scripts/check-i18n.js)'
node (Join-Path $root 'scripts\check-i18n.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: i18n guard reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

# Time -> timestamp conversion is calendar/timezone math. Unit tests alone would be
# Rust grading Rust, so this probe recomputes every expected epoch with Node's Date
# (the OS timezone database) and diffs it against what the binary actually returns.
Write-Host '==> time stamp cross-check (node scripts/check-time-probe.js)'
node (Join-Path $root 'scripts\check-time-probe.js')
if ($LASTEXITCODE -ne 0) { $fail++; Write-Host '  FAIL: time probe reported a problem' -ForegroundColor Red }
else { Write-Host '  OK' -ForegroundColor Green }

Check 'index built' @('index')
$pluginsOut = Check 'plugins discovered' @('plugins')
if ($pluginsOut -notmatch 'translate') {
  $fail++
  Write-Host '  FAIL: translate plugin not discovered' -ForegroundColor Red
}

Write-Host '--- search by pinyin initials (jsb) should find Notepad'
$f = Join-Path $work 'search-pinyin.txt'
$code = Run @('search', $jsb, '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'otepad') {
  Write-Host '  OK' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code, matched=$($text -match 'otepad'))" -ForegroundColor Red
}

Check 'search by Chinese app name' @('search', ('"' + $notepad + '"'))

# Built-in calculator: expressions must produce a result row, and ordinary
# app names must NOT be hijacked by it.
foreach ($case in @(
    @{ q = '6*7'; expect = '42'; hijack = $false },
    @{ q = 'sqrt(16)+2^3'; expect = '12'; hijack = $false },
    @{ q = '1,000+1'; expect = '1,001'; hijack = $false },
    @{ q = '-2^2'; expect = '-4'; hijack = $false },
    @{ q = 'chrome'; expect = ''; hijack = $true },
    @{ q = '1700000000'; expect = ''; hijack = $true }
)) {
  $f = Join-Path $work 'calc.txt'
  $code = Run @('search', ('"' + $case.q + '"')) $f
  $text = ReadOut $f
  Write-Host "--- query ""$($case.q)"""
  if ($case.hijack) {
    # These must fall through to app/no-result; a calc row here is a hijack
    if ($text -match 'calc') {
      $fail++; Write-Host "  FAIL: query was hijacked by the calculator" -ForegroundColor Red
    } else {
      Write-Host '  OK (not hijacked)' -ForegroundColor Green
    }
  } elseif ($code -eq 0 -and $text -match [regex]::Escape($case.expect)) {
    Write-Host "  OK -> $($case.expect)" -ForegroundColor Green
  } else {
    $fail++
    Write-Host "  FAIL: expected $($case.expect), exit $code" -ForegroundColor Red
    Write-Host (([string]$text).Trim())
  }
}

Check 'plugin-run: plain JS plugin' @('plugin-run', 'verify-smoke', 'greet', 'hello-efto')

# timestamp-ts is a bidirectional converter now. A literal that carries its own offset
# must produce a fixed epoch pair (timezone-independent), and feeding that epoch back
# must land on the same calendar day again.
Write-Host '--- plugin-run: timestamp-ts time -> stamp' -ForegroundColor Cyan
$f = Join-Path $work 'ts-forward.txt'
$code = Run @('plugin-run', 'timestamp-ts', 'ts', '2026-11-17T14:30:00+08:00') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"1794897000"' -and $text -match '"1794897000000"') {
  Write-Host '  OK (SWC strip + nested require + sec/ms rows)' -ForegroundColor Green
} else {
  $fail++
  Write-Host '  FAIL: expected the epoch pair of 2026-11-17T14:30:00+08:00' -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

Write-Host '--- plugin-run: timestamp-ts stamp -> time' -ForegroundColor Cyan
$f = Join-Path $work 'ts-reverse.txt'
$code = Run @('plugin-run', 'timestamp-ts', 'ts', '1794897000') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '2026-11-1[67]' -and $text -match 'ISO 8601') {
  Write-Host '  OK (local time + ISO rows)' -ForegroundColor Green
} else {
  $fail++
  Write-Host '  FAIL: expected a 2026-11-1x local time and an ISO 8601 row' -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
Check 'plugin-run: hosts plugin reads native capability' @('plugin-run', 'hosts', 'hosts', 'hosts')
# Empty input initializes the translator without making a model request.
node (Join-Path $root 'plugins\translate\tests\run-all.js')
if ($LASTEXITCODE -ne 0) { $fail++ }
Write-Host '--- plugin-run: translate with empty payload' -ForegroundColor Cyan
$f = Join-Path $work 'translate-empty.txt'
$code = Run @('plugin-run', 'translate', 'fy') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'page:translation' -and $text -match 'languages') {
  Write-Host '  OK (translation workspace initialized)' -ForegroundColor Green
} else {
  $fail++
  Write-Host '  FAIL: expected translation workspace state' -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
Check 'plugin-run: unknown plugin must fail loudly' @('plugin-run', 'nope', 'x', 'y') $true

# Watchdog: an infinite loop must be terminated by the 3s default execution
# budget (not the unrelated two-minute async capability limit) and reported
# as a distinct exit code (4), not as a generic failure (1).
$loopDir = Join-Path $work 'loop-plugin'
New-Item -ItemType Directory -Force -Path $loopDir | Out-Null
[System.IO.File]::WriteAllText(
  (Join-Path $loopDir 'efto-plugin.json'),
  '{"name":"verify-loop","version":"0.0.1","main":"main.js"}',
  $utf8NoBom)
[System.IO.File]::WriteAllText(
  (Join-Path $loopDir 'main.js'),
  "exports.onPluginEnter = function () { while (true) {} };",
  $utf8NoBom)
$env:EFTO_PLUGIN_DIRS = $env:EFTO_PLUGIN_DIRS + ';' + $loopDir
Write-Host '==> watchdog: infinite loop exits 4 with exec_timeout'
$f = Join-Path $work 'loop.txt'
$code = Run @('plugin-run', 'verify-loop', 'go', 'x', '--wait-ms', '4500', '--json') $f
$text = ReadOut $f
if ($code -eq 4 -and $text -match '"exec_timeout":true' -and $text -match '3000ms' -and $text -match '"capability_timeout":false') {
  Write-Host '  OK (execution timeout reported distinctly)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# Official plugin set: each of the three plugins packages independently, a missing
# icon aborts packaging with the plugin id named, and each plugin still runs its
# documented example.
Write-Host '==> official plugin set (package + examples)'
$packOut = Join-Path $work 'pack-out'
if (Test-Path -LiteralPath $packOut) { Remove-Item -Recurse -Force -LiteralPath $packOut }
$packScript = Join-Path $PSScriptRoot 'package-plugins.ps1'
pwsh -NoProfile -ExecutionPolicy Bypass -File $packScript -OutDir $packOut -Only 'timestamp-ts,text-beautify,markdown' 2>&1 | Out-Null
$zipNames = @()
if (Test-Path -LiteralPath $packOut) { $zipNames = @(Get-ChildItem -LiteralPath $packOut -Filter '*.zip' | ForEach-Object { $_.Name }) }
$hasAll = ($zipNames -match '^timestamp-ts-') -and ($zipNames -match '^text-beautify-') -and ($zipNames -match '^markdown-')
if ($hasAll) {
  Write-Host '  OK (three packages built independently)' -ForegroundColor Green
} else {
  $fail++
  Write-Host ('  FAIL: missing zips: ' + ($zipNames -join ',')) -ForegroundColor Red
}
# A missing icon must abort packaging and name the plugin id.
$cleanDir = Join-Path $work 'clean-import'
if (Test-Path -LiteralPath $cleanDir) { Remove-Item -Recurse -Force -LiteralPath $cleanDir }
New-Item -ItemType Directory -Force -Path $cleanDir | Out-Null
$cleanOk = $true
foreach ($z in (Get-ChildItem -LiteralPath $packOut -Filter '*.zip' -ErrorAction SilentlyContinue)) {
  $dest = Join-Path $cleanDir ($z.BaseName)
  Expand-Archive -LiteralPath $z.FullName -DestinationPath $dest -Force
  $cf = Join-Path $work ('check-' + $z.BaseName + '.txt')
  $cc = Run @('plugin-check', $dest, '--json') $cf
  $ct = ReadOut $cf
  if ($cc -ne 0 -or $ct -notmatch '"ok":true') {
    $cleanOk = $false
    Write-Host ("  FAIL: unpacked package failed plugin-check: " + $z.Name) -ForegroundColor Red
    Write-Host (([string]$ct).Trim())
  }
}
if ($cleanOk) {
  Write-Host '  OK (each unpacked package validates in a clean directory)' -ForegroundColor Green
} else {
  $fail++
}
$badRoot = Join-Path $work 'bad-plugins'
if (Test-Path -LiteralPath $badRoot) { Remove-Item -Recurse -Force -LiteralPath $badRoot }
New-Item -ItemType Directory -Force -Path $badRoot | Out-Null
Copy-Item -Recurse -LiteralPath (Join-Path $root 'plugins\timestamp-ts') -Destination (Join-Path $badRoot 'timestamp-ts') -Force
Remove-Item -LiteralPath (Join-Path $badRoot 'timestamp-ts\logo.png') -Force
$badOut = Join-Path $work 'bad-pack-out'
$badLog = Join-Path $work 'bad-pack.txt'
$badLine = '"' + (Get-Command pwsh).Source + '" -NoProfile -ExecutionPolicy Bypass -File "' + $packScript + '" -OutDir "' + $badOut + '" -PluginsRoot "' + $badRoot + '" > "' + $badLog + '" 2>&1'
cmd /c $badLine | Out-Null
$badCode = $LASTEXITCODE
$badText = ReadOut $badLog
if ($badCode -ne 0 -and $badText -match 'timestamp-ts' -and $badText -match 'logo') {
  Write-Host '  OK (missing icon aborts packaging and names the plugin id)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: missing icon did not abort packaging (exit $badCode)" -ForegroundColor Red
  Write-Host (([string]$badText).Trim())
}
# Each plugin runs its documented example through the CLI without a GUI.
$f = Join-Path $work 'official-ts.txt'
$code = Run @('plugin-run', 'timestamp-ts', 'ts', '2026-11-17T14:30:00+08:00', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (timestamp-ts example runs)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$f = Join-Path $work 'official-tb.txt'
$code = Run @('plugin-run', 'text-beautify', 'format', '{"a":1}', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (text-beautify example runs)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$f = Join-Path $work 'official-md.txt'
$code = Run @('plugin-run', 'markdown', 'md', 'hello', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (markdown example runs)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

$env:EFTO_UPDATE_TEST_DATA_ROOT = $previousGrantRoot

# everything: pure JS logic (CSV parsing, noise filter, es arg building) runs
# Plugin scaffolding and dev mode: init produces a runnable TS plugin without
# Node, refuses to overwrite a non-empty dir, check rejects enum, dev reloads
# only when the edited source is valid.
Write-Host '==> plugin-init / plugin-check / plugin-dev'
$scaffoldDir = Join-Path $work 'dev-plugin'
if (Test-Path -LiteralPath $scaffoldDir) { Remove-Item -Recurse -Force -LiteralPath $scaffoldDir }
$f = Join-Path $work 'pinit.txt'
$code = Run @('plugin-init', $scaffoldDir, '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true' -and (Test-Path (Join-Path $scaffoldDir 'logo.png')) -and (Test-Path (Join-Path $scaffoldDir 'main.ts'))) {
  Write-Host '  OK (scaffold written with logo.png and main.ts)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Re-running init on the non-empty directory must fail and keep the contents.
$f = Join-Path $work 'pinit2.txt'
$code = Run @('plugin-init', $scaffoldDir, '--json') $f
$text = ReadOut $f
if ($code -ne 0 -and $text -match 'target_not_empty') {
  Write-Host '  OK (non-empty dir refused)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: non-empty target was not refused (exit $code)" -ForegroundColor Red
}
# plugin-check passes on the generated TS plugin.
$f = Join-Path $work 'pcheck.txt'
$code = Run @('plugin-check', $scaffoldDir, '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (generated plugin validates)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# A TS file that uses enum must fail validation and name the source file.
$mainTs = Join-Path $scaffoldDir 'main.ts'
$origMain = [System.IO.File]::ReadAllText($mainTs)
[System.IO.File]::WriteAllText($mainTs, $origMain + "`nconst enum Bad { A = 1 }`n", $utf8NoBom)
$f = Join-Path $work 'pcheck-enum.txt'
$code = Run @('plugin-check', $scaffoldDir, '--json') $f
$text = ReadOut $f
if ($code -ne 0 -and $text -match 'enum' -and $text -match 'main\.ts') {
  Write-Host '  OK (enum rejected with a located file)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: enum was not rejected with a file location (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Fixing the source makes check pass again, and dev mode reports the reload.
[System.IO.File]::WriteAllText($mainTs, $origMain, $utf8NoBom)
$f = Join-Path $work 'pcheck-fixed.txt'
$code = Run @('plugin-check', $scaffoldDir, '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (fixing the file restores validation)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
}
$f = Join-Path $work 'pdev.txt'
$code = Run @('plugin-dev', $scaffoldDir, '--wait-ms', '1200', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"reloaded":[1-9]' -and $text -match '"instances":1') {
  Write-Host '  OK (dev mode reloads one instance)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# Plugin capability grants: an undeclared/unapproved capability must be refused
# with an explicit error (never silently allowed, never hanging), approving makes
# it pass, and changing the plugin body invalidates the old grant.
Write-Host '==> plugin capability grants'
$grantDir = Join-Path $work 'grant-plugin'
if (Test-Path -LiteralPath $grantDir) { Remove-Item -Recurse -Force -LiteralPath $grantDir }
New-Item -ItemType Directory -Force -Path $grantDir | Out-Null
[System.IO.File]::WriteAllText(
  (Join-Path $grantDir 'efto-plugin.json'),
  '{"name":"verify-grant","version":"0.0.1","main":"main.js","permissions":["clipboard"]}',
  $utf8NoBom)
[System.IO.File]::WriteAllText(
  (Join-Path $grantDir 'main.js'),
  "exports.onPluginEnter = function () { try { efto.copyText('x'); console.log('GRANT copied'); } catch (e) { console.log('GRANT denied: ' + String(e)); } };",
  $utf8NoBom)
$env:EFTO_PLUGIN_DIRS = $env:EFTO_PLUGIN_DIRS + ';' + $grantDir
# Make sure no stale grant from an earlier run is left behind.
$previousGrantRoot = $env:EFTO_UPDATE_TEST_DATA_ROOT
$env:EFTO_UPDATE_TEST_DATA_ROOT = Join-Path $work ('grants-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $env:EFTO_UPDATE_TEST_DATA_ROOT | Out-Null
$grantsFile = Join-Path $env:EFTO_UPDATE_TEST_DATA_ROOT 'plugin-grants.json'
$grantsBackup = ''
if (Test-Path -LiteralPath $grantsFile) {
  $grantsBackup = [System.IO.File]::ReadAllText($grantsFile)
  Remove-Item -Force -LiteralPath $grantsFile
}
$f = Join-Path $work 'grant-deny.txt'
$code = Run @('plugin-run', 'verify-grant', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'GRANT denied' -and $text -notmatch 'GRANT copied') {
  Write-Host '  OK (unapproved capability refused with an explicit error)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: expected an explicit refusal (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Approve the declared capability, then the same call must pass.
$f = Join-Path $work 'grant-approve.txt'
$code = Run @('plugin-grant', 'verify-grant', '--permissions', 'clipboard', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (grant approved)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$f = Join-Path $work 'grant-allow.txt'
$code = Run @('plugin-run', 'verify-grant', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'GRANT copied') {
  Write-Host '  OK (granted capability allowed)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: granted capability was still refused (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Replace the plugin body under the same id: the old grant must NOT be inherited.
[System.IO.File]::WriteAllText(
  (Join-Path $grantDir 'main.js'),
  "exports.onPluginEnter = function () { try { efto.copyText('x'); console.log('GRANT copied-v2'); } catch (e) { console.log('GRANT denied: ' + String(e)); } };",
  $utf8NoBom)
$f = Join-Path $work 'grant-replace.txt'
$code = Run @('plugin-run', 'verify-grant', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'GRANT denied' -and $text -notmatch 'copied-v2') {
  Write-Host '  OK (replaced plugin does not inherit the old grant)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: old grant was inherited after the content changed (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Revoke is idempotent and reported.
$f = Join-Path $work 'grant-revoke.txt'
$code = Run @('plugin-grant', 'verify-grant', '--revoke', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"revoked":true') {
  Write-Host '  OK (grant revoked)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# List mode reports the pending/declared state.
$f = Join-Path $work 'grant-list.txt'
$code = Run @('plugin-grant', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'verify-grant' -and $text -match 'pending_review') {
  Write-Host '  OK (list reports declared/granted state)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
}

# A same-name override must fail until its real directory is explicitly trusted.
Write-Host '==> bundled plugin default grants'
$bundledProbe = Join-Path $env:EFTO_UPDATE_TEST_DATA_ROOT 'text-beautify'
if (Test-Path -LiteralPath $bundledProbe) { Remove-Item -Recurse -Force -LiteralPath $bundledProbe }
New-Item -ItemType Directory -Force -Path $bundledProbe | Out-Null
[System.IO.File]::WriteAllText(
  (Join-Path $bundledProbe 'efto-plugin.json'),
  '{"name":"text-beautify","version":"0.0.1","main":"main.js","permissions":["clipboard"]}',
  $utf8NoBom)
[System.IO.File]::WriteAllText(
  (Join-Path $bundledProbe 'main.js'),
  "exports.onPluginEnter = function () { try { efto.copyText('x'); console.log('BUNDLED copied'); } catch (e) { console.log('BUNDLED denied: ' + String(e)); } };",
  $utf8NoBom)
$savedDirs = $env:EFTO_PLUGIN_DIRS
$env:EFTO_PLUGIN_DIRS = $bundledProbe + ';' + $savedDirs
# Start from an empty grants file so no record exists for the bundled id.
if (Test-Path -LiteralPath $grantsFile) { Remove-Item -Force -LiteralPath $grantsFile }
$f = Join-Path $work 'bundled-list.txt'
$code = Run @('plugin-run','text-beautify','go','x','--json') $f
if ($code -ne 0 -or (ReadOut $f) -notmatch 'BUNDLED denied') {
  $fail++
  Write-Host 'FAIL: same-name override must not be trusted' -ForegroundColor Red
}
$code = Run @('plugin-trust','text-beautify',$bundledProbe,'--json') $f
if ($code -ne 0) { $fail++; Write-Host (ReadOut $f) }
$code = Run @('plugin-grant','--json') $f
$row = ((ReadOut $f | ConvertFrom-Json).plugins | Where-Object { $_.plugin -eq 'text-beautify' })
if ($code -ne 0 -or !$row.default_open) { $fail++; Write-Host 'FAIL: trusted development grant' }
# 2) No grant record: the declared capability works right away.
$f = Join-Path $work 'bundled-open.txt'
$code = Run @('plugin-run', 'text-beautify', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'BUNDLED copied' -and $text -notmatch 'BUNDLED denied') {
  Write-Host '  OK (bundled plugin open by default)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: bundled plugin was refused without a grant record (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# Explicit old approval + an added declaration. Trust is local to this exact directory.
$code = Run @('plugin-grant','text-beautify','--permissions','clipboard','--json') $f
if ($code -ne 0) { $fail++; Write-Host (ReadOut $f) }
[System.IO.File]::WriteAllText(
  (Join-Path $bundledProbe 'efto-plugin.json'),
  '{"name":"text-beautify","version":"0.0.2","main":"main.js","permissions":["clipboard","file"]}',
  $utf8NoBom)
$code = Run @('plugin-grant','--json') $f
$row = ((ReadOut $f | ConvertFrom-Json).plugins | Where-Object { $_.plugin -eq 'text-beautify' })
if ($code -ne 0 -or !$row.default_open -or $row.granted -notcontains 'file') {
  $fail++; Write-Host 'FAIL: trusted upgrade did not receive new declaration'
}
$code = Run @('plugin-trust','text-beautify','--revoke','--json') $f
if ($code -ne 0) { $fail++; Write-Host (ReadOut $f) }
$code = Run @('plugin-run','text-beautify','go','x','--json') $f
if ($code -ne 0 -or (ReadOut $f) -notmatch 'BUNDLED denied') {
  $fail++; Write-Host 'FAIL: removed directory trust still in effect'
}
$code = Run @('plugin-trust','text-beautify',$bundledProbe,'--json') $f
if ($code -ne 0) { $fail++; Write-Host (ReadOut $f) }
# 3) Revoke: the plugin must be refused in a fresh process (revoke wins over default-open).
$f = Join-Path $work 'bundled-revoke.txt'
$code = Run @('plugin-grant', 'text-beautify', '--revoke', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"revoked":true') {
  Write-Host '  OK (bundled plugin revoked)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$f = Join-Path $work 'bundled-revoked.txt'
$code = Run @('plugin-run', 'text-beautify', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'BUNDLED denied' -and $text -notmatch 'BUNDLED copied') {
  Write-Host '  OK (revoked bundled plugin stays refused)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: revoked bundled plugin was allowed again (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
# 4) Approving again clears the revoked marker and restores the capability.
$f = Join-Path $work 'bundled-approve.txt'
$code = Run @('plugin-grant', 'text-beautify', '--permissions', 'clipboard', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"ok":true') {
  Write-Host '  OK (bundled plugin re-approved)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$f = Join-Path $work 'bundled-restored.txt'
$code = Run @('plugin-run', 'text-beautify', 'go', 'x', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match 'BUNDLED copied' -and $text -notmatch 'BUNDLED denied') {
  Write-Host '  OK (re-approved bundled plugin works again)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL: re-approved bundled plugin was still refused (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}
$env:EFTO_PLUGIN_DIRS = $savedDirs

# Restore the user's grants file exactly as it was.
if ($grantsBackup -ne '') {
  [System.IO.File]::WriteAllText($grantsFile, $grantsBackup, $utf8NoBom)
} elseif (Test-Path -LiteralPath $grantsFile) {
  Remove-Item -Force -LiteralPath $grantsFile
}

# everything: pure JS logic (CSV parsing, noise filter, es arg building) runs
# against a captured real es sample, and checks every capability name the plugin calls
# actually exists in the prelude / UI SDK -- a typo'd capability fails silently at runtime.
# Everything search is a BUILT-IN inline source (like calc/clock): file rows are merged
# below app results in the main dropdown, with no magic prefix. This depends on Everything
# being installed and running, which the suite does not control -- no rows at all means
# SKIP (with the reason), never a pass.
Write-Host '==> everything inline source (real es.exe + Everything index)'
$f = Join-Path $work 'es.txt'
$code = Run @('search', '"ext:exe"', '--kind', 'file') $f
$text = ReadOut $f
if ($text -match '\(everything\)') {
  if ($text -match 'RECYCLE') {
    $fail++; Write-Host '  FAIL: recycle-bin noise leaked into inline rows' -ForegroundColor Red
  } else {
    Write-Host '  OK (file rows merged below app results, no noise)' -ForegroundColor Green
  }
} elseif ($code -eq 3) {
  Write-Host '  SKIP: no rows at all -- Everything not installed/running; not counted as pass' -ForegroundColor Yellow
} else {
  $fail++
  Write-Host "  FAIL (exit $code): unexpected search failure" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# run-command: the search-box command source must have an equivalent scriptable
# entry so agents can exercise it without the GUI.
Write-Host '==> run-command: dry-run resolves a shell'
$out = Check 'run-command: dry-run' @('run-command', 'echo efto-verify', '--dry-run')
if ($out -notmatch 'powershell|pwsh|cmd|bash|wsl|zsh|fish') {
  $fail++; Write-Host '  FAIL: dry-run output does not look like a shell command' -ForegroundColor Red
}
Write-Host '==> run-command: echo round-trip'
$out = Check 'run-command: echo' @('run-command', 'echo efto-verify')
if ($out -notmatch 'efto-verify') {
  $fail++; Write-Host '  FAIL: stdout missing the echo marker' -ForegroundColor Red
}

# capabilities: the machine-readable contract an agent reads before acting. If the
# advertised exit codes or the dry-run surface drift, agents break silently.
Write-Host '==> capabilities --json'
$f = Join-Path $work 'caps.txt'
$code = Run @('capabilities', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"not_found": 3' -and $text -match '"--dry-run"') {
  Write-Host '  OK (subcommands, exit codes and dry-run surface advertised)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# --dry-run must report without executing: this file must stay unopened.
# bench with the probe off must not write samples: the JSON has to say so.
Write-Host '==> bench --probe off (no samples written)'
$f = Join-Path $work 'bench.txt'
$code = Run @('bench', '--json', '--samples', '1', '--warmup', '0', '--cold', '0', '--plugin', 'none', '--probe', 'off') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"probe_enabled": false' -and $text -match '"samples_written": 0' -and $text -match '"fixture_apps": 1000') {
  Write-Host '  OK (probe off: no sample file, fixture and report fields present)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# --dry-run must report without executing: this file must stay unopened.
Write-Host '==> files --dry-run'
$probe = Join-Path $work 'probe.txt'
Set-Content -LiteralPath $probe -Value 'probe' -Encoding ASCII
$f = Join-Path $work 'files.txt'
$code = Run @('files', ('"' + $probe + '"'), '--dry-run', '--json') $f
$text = ReadOut $f
if ($code -eq 0 -and $text -match '"dry_run":true') {
  Write-Host '  OK (reported without opening)' -ForegroundColor Green
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
  Write-Host (([string]$text).Trim())
}

# A PID that cannot exist must be "not found" (3), never a silent success.
Check 'focus: unknown pid is not-found' @('focus', '--pid', '999999', '--dry-run') $true

Write-Host '==> launch + cleanup (starts Notepad, stops that exact PID)'
# Start-Process with file redirection instead of cmd /c:
#   - cmd re-encodes CJK arguments through the ANSI code page and can mangle them;
#   - the launched GUI child then does not inherit our console/pipe handles,
#     so this script cannot be blocked by it.
$outFile = Join-Path $work 'launch.txt'
$errFile = Join-Path $work 'launch.err.txt'
$prev = $env:RUST_LOG
$env:RUST_LOG = 'info'
$proc = Start-Process -FilePath $exe -ArgumentList @('launch', $jsb) `
  -NoNewWindow -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile
$null = $proc.WaitForExit(30000)
$code = if ($proc.HasExited) { $proc.ExitCode } else { -1 }
$env:RUST_LOG = $prev
$text = ''
if (Test-Path -LiteralPath $outFile) { $text = [string](Get-Content -LiteralPath $outFile -Raw -Encoding UTF8) }
# tracing goes to stderr now (stdout must stay clean for --json); pid log lands there
$errText = ''
if (Test-Path -LiteralPath $errFile) { $errText = [string](Get-Content -LiteralPath $errFile -Raw -Encoding UTF8) }
Write-Host ([string]$text).Trim()
$m = [regex]::Match($text + "`n" + $errText, 'pid=(\d+)')
if ($m.Success) {
  $targetPid = [int]$m.Groups[1].Value
  Start-Sleep -Seconds 1
  $alive = Get-Process -Id $targetPid -ErrorAction SilentlyContinue
  if ($alive) { Write-Host "  child alive: $($alive.ProcessName) (pid $targetPid)" -ForegroundColor Green }
  Stop-Process -Id $targetPid -Force -ErrorAction SilentlyContinue
  Write-Host "  stopped pid=$targetPid (cleanup done)" -ForegroundColor Green
  Write-Host '  OK' -ForegroundColor Green
} elseif ($code -eq 0) {
  Write-Host '  launched via ShellExecute (no pid in log); close that window manually' -ForegroundColor Yellow
} else {
  $fail++
  Write-Host "  FAIL (exit $code)" -ForegroundColor Red
}

Write-Host ''
if ($fail -eq 0) { Write-Host 'ALL CHECKS PASSED' -ForegroundColor Green }
else { Write-Host "$fail CHECK(S) FAILED" -ForegroundColor Red }
exit $fail
