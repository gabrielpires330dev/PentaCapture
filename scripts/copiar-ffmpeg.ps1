# Copia o ffmpeg.exe instalado no PC para ui/src-tauri/bin, de onde o
# instalador do PentaCapture o empacota junto com o app.
# Precisa de um FFmpeg 8 ou mais novo com o filtro gfxcapture
# (ex.: winget install Gyan.FFmpeg).
$ErrorActionPreference = "Stop"
$src = (Get-Command ffmpeg -ErrorAction SilentlyContinue).Source
if (-not $src) { throw "ffmpeg não encontrado no PATH. Instale com: winget install Gyan.FFmpeg" }
if (-not ((& $src -hide_banner -filters) -match "gfxcapture")) {
    throw "O FFmpeg em $src não tem o filtro gfxcapture (precisa da versão 8 ou mais nova)."
}
$dest = Join-Path $PSScriptRoot "..\ui\src-tauri\bin"
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $src (Join-Path $dest "ffmpeg.exe") -Force
Write-Host "Copiado: $src -> $dest\ffmpeg.exe"
