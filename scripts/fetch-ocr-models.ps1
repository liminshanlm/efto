# Download PP-OCRv6 / PP-OCRv4 models for the offline OCR plugin into tools/ocr-models/.
#
# ASCII-ONLY by convention: Windows PowerShell 5.1 decodes .ps1 as ANSI, so
# non-ASCII literals can corrupt statements. Keep this file ASCII.
#
#   pwsh -ExecutionPolicy Bypass -File scripts/fetch-ocr-models.ps1
param(
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$repo = (Resolve-Path "$PSScriptRoot/..").Path
if (-not $OutDir) { $OutDir = "$repo/tools/ocr-models" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$models = @(
    @{
        name = 'PP-OCRv6_det_small.onnx'
        sha256 = '090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f'
        url = 'https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv6/det/PP-OCRv6_det_small.onnx'
    },
    @{
        name = 'PP-OCRv6_rec_small.onnx'
        sha256 = '6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884'
        url = 'https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv6/rec/PP-OCRv6_rec_small.onnx'
    },
    @{
        name = 'ppocrv6_dict.txt'
        sha256 = 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d'
        url = 'https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/dict/ppocrv6_dict.txt'
    },
    @{
        name = 'ch_ppocr_mobile_v2.0_cls_mobile.onnx'
        sha256 = 'e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c'
        url = 'https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/cls/ch_ppocr_mobile_v2.0_cls_mobile.onnx'
    }
)

foreach ($m in $models) {
    $target = "$OutDir/$($m.name)"
    if (Test-Path -LiteralPath $target) {
        $existing = (Get-FileHash -Algorithm SHA256 -LiteralPath $target).Hash.ToLowerInvariant()
        if ($existing -eq $m.sha256) {
            Write-Host "ok $($m.name) (cached)"
            continue
        }
        Write-Host "hash mismatch for cached $($m.name), re-downloading"
    }
    Write-Host "downloading $($m.name) ..."
    $tmp = "$target.download"
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    Invoke-WebRequest -Uri $m.url -OutFile $tmp -UseBasicParsing
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $tmp).Hash.ToLowerInvariant()
    if ($actual -ne $m.sha256) {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        throw "sha256 mismatch for $($m.name): got $actual expected $($m.sha256)"
    }
    Move-Item -LiteralPath $tmp -Destination $target -Force
    Write-Host "ok $($m.name)"
}

Write-Host "done: $OutDir"
