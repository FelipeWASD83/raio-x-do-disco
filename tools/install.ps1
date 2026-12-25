# Installs Raio-X do Disco for the current user, without admin:
#   %LOCALAPPDATA%\Programs\Raio-X do Disco\raio-x-do-disco.exe
#   Start Menu shortcut "Raio-X do Disco"
#
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1             builds if needed
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1 -Build      always builds
# To remove: delete that folder and the shortcut.
param([switch]$Build)
$ErrorActionPreference = "Stop"

$source = Split-Path -Parent $PSScriptRoot
$name = "raio-x-do-disco"
$built = Join-Path $source "target\release\$name.exe"
if ($Build -or -not (Test-Path $built)) {
    Push-Location $source
    cargo build --release --locked
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) { throw "cargo build failed" }
}
$wanted = (Select-String -Path (Join-Path $source "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$version = (Get-Item $built).VersionInfo.ProductVersion
if ($version -ne $wanted) { throw "$name.exe is $version and Cargo.toml says ${wanted}: run again with -Build" }

$dir = Join-Path $env:LOCALAPPDATA "Programs\Raio-X do Disco"
$exe = Join-Path $dir "$name.exe"
if (Get-Process -Name $name -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    throw "Raio-X do Disco is open. Close it and run this again."
}
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $built $exe -Force

$menu = Join-Path ([Environment]::GetFolderPath("Programs")) "Raio-X do Disco.lnk"
$lnk = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
$lnk.TargetPath = $exe
$lnk.Arguments = ""
$lnk.WorkingDirectory = $dir
$lnk.IconLocation = "$exe,0"
$lnk.Description = "Mostra o que ocupa espaco no disco"
$lnk.Save()

Write-Host "Raio-X do Disco $version installed in $dir"
Write-Host "Shortcut: $menu"
