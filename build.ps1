# Compile PhoneLink et copie PhoneLink.exe a cote de ce script.
# .\build.ps1          -> version release (sans console)
# .\build.ps1 -Debug   -> version debug (console visible avec les journaux)
param([switch]$Debug)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if ($Debug) { cargo build } else { cargo build --release }
if ($LASTEXITCODE -ne 0) { throw "Echec de compilation" }

$profileDir = if ($Debug) { 'debug' } else { 'release' }
Copy-Item (Join-Path $PSScriptRoot "target\$profileDir\phonelink.exe") (Join-Path $PSScriptRoot 'PhoneLink.exe') -Force
Write-Host "OK -> $(Join-Path $PSScriptRoot 'PhoneLink.exe')"
