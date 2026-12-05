# Builds the release: one file dist\Restcull.exe (UI, worker scripts, models and uv are inside) + SHA-256 sum.
# The Python environment (.venv) is created on first run on the target machine (uv + requirements.lock).
# Requires: Rust (cargo), Node (npm), NASM and CMake in PATH (turbojpeg), uv in PATH (copied to bundle\ and embedded).
param([string]$Out = "$PSScriptRoot\dist", [switch]$SkipUi)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not $SkipUi) {
    Push-Location ui
    if (-not (Test-Path node_modules)) { npm ci; if ($LASTEXITCODE) { throw "npm ci failed" } }
    npm run build; if ($LASTEXITCODE) { throw "UI build failed" }
    Pop-Location
}

# uv is embedded in the exe at compile time
$uv = (Get-Command uv -ErrorAction Stop).Source
Copy-Item $uv "$PSScriptRoot\bundle\uv.exe" -Force

cargo build --release; if ($LASTEXITCODE) { throw "cargo build failed" }

New-Item -ItemType Directory -Force $Out | Out-Null
$dest = Join-Path $Out "Restcull.exe"
Copy-Item "$PSScriptRoot\target\release\restcull.exe" $dest -Force
$hash = (Get-FileHash $dest -Algorithm SHA256).Hash.ToLower()
"$hash *Restcull.exe" | Set-Content (Join-Path $Out "Restcull.exe.sha256") -Encoding ascii
$mb = [math]::Round((Get-Item $dest).Length / 1MB, 1)
"Done: $dest ($mb MB)`nSHA-256: $hash"
