# Package plugins as standalone zip files for distribution / manual install.
#
# ASCII-ONLY by convention: Windows PowerShell 5.1 decodes .ps1 as ANSI, so
# non-ASCII literals can corrupt statements. Keep this file ASCII.
#
# The archive root is the plugin directory itself (efto-plugin.json at top),
# which is what the settings-page import and a manual unzip into
# ~/.efto/plugins both expect.
#
#   powershell -ExecutionPolicy Bypass -File scripts/package-plugins.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/package-plugins.ps1 -Only markdown,timestamp-ts
param(
    [string]$OutDir = '',
    [string[]]$Only = @(),
    # Optional override: package from another directory (used by fixtures/tests).
    [string]$PluginsRoot = ''
)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$pluginsRoot = if ($PluginsRoot) { $PluginsRoot } else { Join-Path $repo 'plugins' }
if (-not (Test-Path -LiteralPath $pluginsRoot)) { throw "plugins directory not found: $pluginsRoot" }
if (-not $OutDir) { $OutDir = Join-Path $repo 'dist\plugins' }

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# `powershell -File` passes "-Only a,b" as one string, so split on commas too.
$wanted = @()
foreach ($entry in $Only) { $wanted += ($entry -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }

$ocrModelsDir = Join-Path $repo 'tools\ocr-models'
$ocrModelHashes = @{
    'PP-OCRv6_det_small.onnx' = '090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f'
    'PP-OCRv6_rec_small.onnx' = '6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884'
    'ppocrv6_dict.txt' = 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d'
    'ch_ppocr_mobile_v2.0_cls_mobile.onnx' = 'e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c'
}
# Must stay in sync with crates/core/src/plugins/import.rs.
$maxUnpackedBytes = 64 * 1024 * 1024
$maxEntries = 5000

function Get-StageStats {
    param([string]$Root)
    $files = @(Get-ChildItem -LiteralPath $Root -Recurse -Force -File)
    $bytes = 0
    foreach ($f in $files) { $bytes += $f.Length }
    return @{ Bytes = $bytes; Entries = $files.Count }
}

function Assert-OcrModels {
    foreach ($name in $ocrModelHashes.Keys) {
        $p = Join-Path $ocrModelsDir $name
        if (-not (Test-Path -LiteralPath $p)) {
            throw "OCR model missing: $p (run scripts/fetch-ocr-models.ps1 first)"
        }
        $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash.ToLowerInvariant()
        if ($actual -ne $ocrModelHashes[$name]) {
            throw "OCR model hash mismatch: $p"
        }
    }
}

function Copy-OcrStage {
    param([string]$PluginDir, [string]$Stage, [string]$Platform)
    $skip = @('node_modules', 'vendor', 'models', 'tests')
    Get-ChildItem -LiteralPath $PluginDir -Force | ForEach-Object {
        if ($skip -contains $_.Name) { return }
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $Stage $_.Name) -Recurse -Force
    }

    # Models (verified above)
    $modelsStage = Join-Path $Stage 'models'
    New-Item -ItemType Directory -Force -Path $modelsStage | Out-Null
    foreach ($name in $ocrModelHashes.Keys) {
        Copy-Item -LiteralPath (Join-Path $ocrModelsDir $name) -Destination (Join-Path $modelsStage $name) -Force
    }

    $nmSrc = Join-Path $PluginDir 'node_modules'
    if (-not (Test-Path -LiteralPath $nmSrc)) {
        throw "plugins/ocr/node_modules not found; run: npm install --prefix plugins/ocr"
    }
    $nmDst = Join-Path $Stage 'node_modules'

    # onnxruntime-node: keep dist + package.json + only this platform's native files.
    $ortSrc = Join-Path $nmSrc 'onnxruntime-node'
    $ortDst = Join-Path $nmDst 'onnxruntime-node'
    New-Item -ItemType Directory -Force -Path $ortDst | Out-Null
    Copy-Item -LiteralPath (Join-Path $ortSrc 'package.json') -Destination (Join-Path $ortDst 'package.json') -Force
    Copy-Item -LiteralPath (Join-Path $ortSrc 'dist') -Destination (Join-Path $ortDst 'dist') -Recurse -Force
    $ortPkg = Get-Content -LiteralPath (Join-Path $ortSrc 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $parts = $Platform.Split('-')
    $nodeOs = if ($parts[0] -eq 'win') { 'win32' } else { 'darwin' }
    $nodeCpu = $parts[1]
    $binSrc = Join-Path $ortSrc ("bin/napi-v3/{0}/{1}" -f $nodeOs, $nodeCpu)
    $binDst = Join-Path $ortDst ("bin/napi-v3/{0}/{1}" -f $nodeOs, $nodeCpu)
    New-Item -ItemType Directory -Force -Path $binDst | Out-Null
    if ($nodeOs -eq 'win32') {
        # 1.20.1 loads DirectML.dll at module init even for CPU-only sessions.
        $nativeFiles = @('onnxruntime.dll', 'DirectML.dll', 'onnxruntime_binding.node')
    } else {
        $nativeFiles = @(("libonnxruntime.{0}.dylib" -f $ortPkg.version), 'onnxruntime_binding.node')
    }
    foreach ($f in $nativeFiles) {
        $sp = Join-Path $binSrc $f
        if (-not (Test-Path -LiteralPath $sp)) { throw "missing onnxruntime-node binary: $sp" }
        Copy-Item -LiteralPath $sp -Destination (Join-Path $binDst $f) -Force
    }

    # onnxruntime-common: package.json + runtime dist only
    $commonSrc = Join-Path $nmSrc 'onnxruntime-common'
    $commonDst = Join-Path $nmDst 'onnxruntime-common'
    New-Item -ItemType Directory -Force -Path $commonDst | Out-Null
    Copy-Item -LiteralPath (Join-Path $commonSrc 'package.json') -Destination (Join-Path $commonDst 'package.json') -Force
    Copy-Item -LiteralPath (Join-Path $commonSrc 'dist') -Destination (Join-Path $commonDst 'dist') -Recurse -Force

    # pngjs: package.json + lib
    $pngSrc = Join-Path $nmSrc 'pngjs'
    $pngDst = Join-Path $nmDst 'pngjs'
    New-Item -ItemType Directory -Force -Path $pngDst | Out-Null
    Copy-Item -LiteralPath (Join-Path $pngSrc 'package.json') -Destination (Join-Path $pngDst 'package.json') -Force
    Copy-Item -LiteralPath (Join-Path $pngSrc 'lib') -Destination (Join-Path $pngDst 'lib') -Recurse -Force

    # jpeg-js: package.json + index.js + lib
    $jpgSrc = Join-Path $nmSrc 'jpeg-js'
    $jpgDst = Join-Path $nmDst 'jpeg-js'
    New-Item -ItemType Directory -Force -Path $jpgDst | Out-Null
    Copy-Item -LiteralPath (Join-Path $jpgSrc 'package.json') -Destination (Join-Path $jpgDst 'package.json') -Force
    Copy-Item -LiteralPath (Join-Path $jpgSrc 'index.js') -Destination (Join-Path $jpgDst 'index.js') -Force
    Copy-Item -LiteralPath (Join-Path $jpgSrc 'lib') -Destination (Join-Path $jpgDst 'lib') -Recurse -Force
}

$count = 0
Get-ChildItem -LiteralPath $pluginsRoot -Directory | ForEach-Object {
    $dir = $_
    $manifestPath = Join-Path $dir.FullName 'efto-plugin.json'
    if (-not (Test-Path -LiteralPath $manifestPath)) { return }
    # Manifests are UTF-8 without BOM; PS 5.1 defaults to ANSI and would corrupt CJK.
    $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if (-not $manifest.name) { throw "missing name field: $manifestPath" }
    if ($wanted.Count -gt 0 -and $wanted -notcontains $manifest.name) { return }

    # --- publish gate: manifest, icon and entry must all be present -------------
    # A plugin with no icon or no runnable entry is incomplete (see AGENTS.md 11),
    # so refuse to package it and name the plugin id in the error.
    $hasBackend = $false
    if ($manifest.main) {
        $mainRel = [string]$manifest.main
        if (Test-Path -LiteralPath (Join-Path $dir.FullName $mainRel)) {
            $hasBackend = $true
        } elseif ($mainRel.ToLower().EndsWith('.js')) {
            # main is main.js but only main.ts exists: the host falls back to .ts
            $tsRel = $mainRel.Substring(0, $mainRel.Length - 3) + '.ts'
            if (Test-Path -LiteralPath (Join-Path $dir.FullName $tsRel)) { $hasBackend = $true }
        }
    }
    $hasUi = $false
    if ($manifest.index) {
        if (Test-Path -LiteralPath (Join-Path $dir.FullName ([string]$manifest.index))) { $hasUi = $true }
    } else {
        foreach ($cand in @('index.html', 'dist/index.html', 'ui/index.html')) {
            if (Test-Path -LiteralPath (Join-Path $dir.FullName $cand)) { $hasUi = $true; break }
        }
    }
    if (-not ($hasBackend -or $hasUi)) {
        throw ("plugin {0}: no runnable entry (main missing and no index.html)" -f $manifest.name)
    }
    if (-not $manifest.logo) {
        throw ("plugin {0}: manifest has no logo field (AGENTS.md requires an icon)" -f $manifest.name)
    }
    $logoPath = Join-Path $dir.FullName ([string]$manifest.logo)
    if (-not (Test-Path -LiteralPath $logoPath)) {
        throw ("plugin {0}: logo file not found: {1}" -f $manifest.name, $manifest.logo)
    }

    $version = if ($manifest.version) { $manifest.version } else { '0.0.0' }

    if ($manifest.name -eq 'ocr') {
        Assert-OcrModels
        $platforms = @('win-x64', 'darwin-arm64')
        foreach ($plat in $platforms) {
            $zipPath = Join-Path $OutDir ("{0}-{1}-{2}.zip" -f $manifest.name, $version, $plat)
            if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
            $stage = Join-Path ([System.IO.Path]::GetTempPath()) ('efto-pack-' + [guid]::NewGuid().ToString('N'))
            New-Item -ItemType Directory -Force -Path $stage | Out-Null
            try {
                Copy-OcrStage -PluginDir $dir.FullName -Stage $stage -Platform $plat
                $stats = Get-StageStats $stage
                if ($stats.Bytes -gt $maxUnpackedBytes) {
                    throw ("ocr {0} staged size {1} bytes exceeds 64 MiB limit ({2} bytes)" -f $plat, $stats.Bytes, $maxUnpackedBytes)
                }
                if ($stats.Entries -gt $maxEntries) {
                    throw ("ocr {0} entry count {1} exceeds limit {2}" -f $plat, $stats.Entries, $maxEntries)
                }
                Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -CompressionLevel Optimal
                $zipSize = [math]::Round((Get-Item -LiteralPath $zipPath).Length / 1KB, 1)
                $unpackedMb = [math]::Round($stats.Bytes / 1MB, 2)
                Write-Host ("packed {0} {1} [{2}] -> {3} ({4} KB, unpacked {5} MB, entries {6})" -f $manifest.name, $version, $plat, $zipPath, $zipSize, $unpackedMb, $stats.Entries)
            } finally {
                Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
        $count++
        return
    }

    $zipPath = Join-Path $OutDir ("{0}-{1}.zip" -f $manifest.name, $version)
    if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }

    # Stage first so the archive root is the plugin itself, not plugins\<name>\.
    $stage = Join-Path ([System.IO.Path]::GetTempPath()) ('efto-pack-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    try {
        Copy-Item -Path (Join-Path $dir.FullName '*') -Destination $stage -Recurse -Force
        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -CompressionLevel Optimal
    } finally {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    }

    $size = [math]::Round((Get-Item -LiteralPath $zipPath).Length / 1KB, 1)
    Write-Host ("packed {0} {1} -> {2} ({3} KB)" -f $manifest.name, $version, $zipPath, $size)
    $count++
}

if ($count -eq 0) { throw "no plugin packaged (check -Only and plugins/*/efto-plugin.json)" }
Write-Host ("done: {0} plugin(s) -> {1}" -f $count, $OutDir)
