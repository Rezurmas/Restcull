# Development helper (Windows): puts CMake and NASM on PATH when they are missing, then runs a cargo command.
#   ./dev.ps1 test                      # cargo test (debug)
#   ./dev.ps1 run --port 47900 ...      # debug server (arguments after "run" go to Restcull); UI and worker are read from disk
#   ./dev.ps1 build                     # cargo build (debug)
# The release package is still built by package.ps1.
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$CargoArgs)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
    $c = Get-ChildItem "C:\Program Files*\Microsoft Visual Studio\*\*\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin" -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
    if (-not $c -and (Test-Path "C:\Program Files\CMake\bin")) { $c = "C:\Program Files\CMake\bin" }
    if ($c) { $env:PATH += ";$c" } else { Write-Warning "cmake not found (needed to compile turbojpeg)" }
}
if (-not (Get-Command nasm -ErrorAction SilentlyContinue)) {
    $n = @($env:RESTCULL_NASM_DIR, "$env:LOCALAPPDATA\bin\NASM", "C:\Program Files\NASM") |
        Where-Object { $_ -and (Test-Path (Join-Path $_ "nasm.exe")) } | Select-Object -First 1
    if ($n) { $env:PATH += ";$n" } else { Write-Warning "nasm not found (set RESTCULL_NASM_DIR to its folder)" }
}
if (-not $CargoArgs) { $CargoArgs = @("build") }
# PowerShell consumes a literal "--", so "run" inserts it: everything after "run" is for the app
if ($CargoArgs[0] -eq "run") { $CargoArgs = @("run", "--") + @($CargoArgs | Select-Object -Skip 1) }
cargo @CargoArgs
exit $LASTEXITCODE
