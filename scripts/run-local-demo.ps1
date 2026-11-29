param(
    [ValidateSet("rust", "java")]
    [string]$ServerType = "rust"
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$ClientExe = "$RootDir\client-rust\target\release\rc-client.exe"

if (-not (Test-Path $ClientExe)) {
    Write-Host "Building rc-client.exe..." -ForegroundColor Cyan
    Push-Location "$RootDir\client-rust"
    cargo build --release
    Pop-Location
}

if ($ServerType -eq "java") {
    $JarPath = "$RootDir\server-java\rc-web\target\rc-web-1.0.0.jar"
    Write-Host "Starting Java Signaling & Relay Server..." -ForegroundColor Green
    Start-Process -FilePath "java" -ArgumentList "-jar `"$JarPath`"" -WorkingDirectory "$RootDir\server-java"
} else {
    Write-Host "Starting Rust Signaling & Relay Server..." -ForegroundColor Green
    Push-Location "$RootDir\server-rust"
    cargo build --release
    Pop-Location
    Start-Process -FilePath "$RootDir\server-rust\target\release\rc-server-rust.exe" -WorkingDirectory "$RootDir\server-rust"
}

Start-Sleep -Seconds 2

$DataA = "$RootDir\target\demo-node-a"
$DataB = "$RootDir\target\demo-node-b"
New-Item -ItemType Directory -Force -Path $DataA | Out-Null
New-Item -ItemType Directory -Force -Path $DataB | Out-Null

Write-Host "Launching Client Instance A and Client Instance B..." -ForegroundColor Cyan
Start-Process -FilePath $ClientExe -ArgumentList "--data-dir `"$DataA`" --server-host 127.0.0.1"
Start-Process -FilePath $ClientExe -ArgumentList "--data-dir `"$DataB`" --server-host 127.0.0.1"
