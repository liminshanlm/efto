# ipmsg/clip.ps1 -- read the clipboard's file drop list (CF_HDROP) as JSON.
# Called by service.js as: powershell.exe -NoProfile -NonInteractive -STA -File clip.ps1
# Prints exactly one JSON object: {"files":[...],"error":"..."}
# Explorer / desktop "copy file" is the only producer of this list; bitmaps are handled
# by the host (efto.pasteImage) instead, so this script never touches images.
# Keep this file pure ASCII (PowerShell 5.1 decodes .ps1 as ANSI).
$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }

$files = New-Object System.Collections.ArrayList
$errorText = ''

try {
  Add-Type -AssemblyName System.Windows.Forms
  foreach ($p in [System.Windows.Forms.Clipboard]::GetFileDropList()) {
    [void]$files.Add([string]$p)
  }
} catch {
  $errorText = $_.Exception.Message
}

$result = [ordered]@{
  files = @($files.ToArray())
  error = $errorText
}
[Console]::Out.Write((ConvertTo-Json -InputObject $result -Compress -Depth 4))