# Gera e publica uma versão nova do PentaCapture no GitHub Releases.
# Quem tem o app instalado recebe o aviso "Versão X disponível" e atualiza
# pelo próprio app.
#
# Uso:  .\scripts\publicar-versao.ps1 1.1.0 "O que mudou nesta versão"
#
# Precisa de:
#   - a chave de assinatura em %USERPROFILE%\.tauri\pentacapture.key
#     (sem ela não dá para publicar atualizações: guarde uma cópia segura);
#   - o ffmpeg.exe em ui\src-tauri\bin (rode scripts\copiar-ffmpeg.ps1);
#   - o GitHub CLI (gh) logado na conta dona do repositório.
param(
    [Parameter(Mandatory = $true)][string]$Versao,
    [string]$Notas = "Melhorias e correções."
)
$ErrorActionPreference = "Stop"
$repo = "gabrielpires330dev/PentaCapture"
$raiz = Resolve-Path (Join-Path $PSScriptRoot "..")
$ui = Join-Path $raiz "ui"
$conf = Join-Path $ui "src-tauri\tauri.conf.json"

if ($Versao -notmatch '^\d+\.\d+\.\d+$') { throw "Versão inválida: use o formato 1.2.3" }
$chave = Join-Path $env:USERPROFILE ".tauri\pentacapture.key"
if (-not (Test-Path $chave)) { throw "Chave de assinatura não encontrada em $chave" }
if (-not (Test-Path (Join-Path $ui "src-tauri\bin\ffmpeg.exe"))) { throw "Falta o ffmpeg.exe: rode scripts\copiar-ffmpeg.ps1" }

# 1) Versão no tauri.conf.json (é a que o app mostra e compara)
$json = Get-Content $conf -Raw -Encoding UTF8
$json = $json -replace '"version":\s*"[^"]+"', "`"version`": `"$Versao`""
[IO.File]::WriteAllText($conf, $json, (New-Object Text.UTF8Encoding $false))

# 2) Compila e assina
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $chave -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
# O Tauri escreve informações no stderr; no PowerShell 5.1 isso não é erro.
$ErrorActionPreference = "Continue"
Push-Location $ui
try { npx tauri build 2>&1 | ForEach-Object { "$_" } }
finally { Pop-Location }
if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar" }
$ErrorActionPreference = "Stop"

$nsis = Join-Path $raiz "target\release\bundle\nsis"
$setup = Get-Item (Join-Path $nsis "PentaCapture_${Versao}_x64-setup.exe")
$assinatura = Get-Content "$($setup.FullName).sig" -Raw

# 3) latest.json: o que o app consulta para saber se há versão nova
$latest = [ordered]@{
    version   = $Versao
    notes     = $Notas
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{
        "windows-x86_64" = @{
            signature = $assinatura.Trim()
            url       = "https://github.com/$repo/releases/download/v$Versao/$($setup.Name)"
        }
    }
}
$latestPath = Join-Path $nsis "latest.json"
[IO.File]::WriteAllText($latestPath, ($latest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))

# 4) Publica no GitHub
$ErrorActionPreference = "Continue"
gh release create "v$Versao" $setup.FullName $latestPath --repo $repo --title "PentaCapture $Versao" --notes $Notas
if ($LASTEXITCODE -ne 0) { throw "Falha ao publicar no GitHub" }
Write-Host "Publicado: https://github.com/$repo/releases/tag/v$Versao"
