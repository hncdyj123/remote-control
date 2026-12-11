$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
Write-Host "==> [1/4] Cross-compiling Rust Signaling & Relay Server for Linux (x86_64-unknown-linux-musl)..." -ForegroundColor Cyan

Push-Location "$RootDir\server-rust"
try {
    cargo build --release --target x86_64-unknown-linux-musl
    if ($LASTEXITCODE -ne 0) { throw "Rust Linux build failed" }
} finally {
    Pop-Location
}

Write-Host "==> [2/4] Building & Verifying Java Signaling & Relay Server (JDK 21 + Maven + PMD)..." -ForegroundColor Cyan
Push-Location "$RootDir\server-java"
try {
    mvn -B package verify
    if ($LASTEXITCODE -ne 0) { throw "Java server build/PMD failed" }
} finally {
    Pop-Location
}

Write-Host "==> [3/4] Assembling Linux deployment directories under dist/linux/..." -ForegroundColor Cyan
$DistLinux = "$RootDir\dist\linux"
$RustPkgDir = "$DistLinux\rc-server-rust-linux-amd64"
$JavaPkgDir = "$DistLinux\rc-server-java-linux"

if (Test-Path $DistLinux) { Remove-Item -Recurse -Force $DistLinux }
New-Item -ItemType Directory -Force -Path $RustPkgDir | Out-Null
New-Item -ItemType Directory -Force -Path $JavaPkgDir | Out-Null

# Copy Rust static Linux binary
Copy-Item "$RootDir\server-rust\target\x86_64-unknown-linux-musl\release\rc-server-rust" "$RustPkgDir\rc-server-rust" -Force

# Write LF-encoded Linux scripts for Rust Server
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$RustStartSh = (@'
#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
chmod +x ./rc-server-rust

export RC_BIND_HOST="${RC_BIND_HOST:-0.0.0.0}"
export RC_SIGNAL_PORT="${RC_SIGNAL_PORT:-21116}"
export RC_RELAY_PORT="${RC_RELAY_PORT:-21117}"
export RC_HTTP_PORT="${RC_HTTP_PORT:-21115}"
# Leave RC_RELAY_SECRET / RC_AUTH_SECRET unset to auto-generate and persist strong random secrets on first run
if [ -n "${RC_RELAY_SECRET:-}" ]; then export RC_RELAY_SECRET; fi
if [ -n "${RC_AUTH_SECRET:-}" ]; then export RC_AUTH_SECRET; fi

mkdir -p logs
nohup ./rc-server-rust > logs/rc-server-rust.log 2>&1 &
echo $! > rc-server-rust.pid
echo "rc-server-rust started (PID=$(cat rc-server-rust.pid)) | Signal=${RC_SIGNAL_PORT} (TCP/UDP) | Relay=${RC_RELAY_PORT} (TCP)"
'@) -replace "`r`n", "`n"

$RustStopSh = (@'
#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
if [ -f rc-server-rust.pid ]; then
    PID=$(cat rc-server-rust.pid)
    kill "$PID" 2>/dev/null || true
    rm -f rc-server-rust.pid
    echo "rc-server-rust stopped (PID=$PID)"
else
    pkill -f "./rc-server-rust" 2>/dev/null || true
    echo "rc-server-rust stop signal sent"
fi
'@) -replace "`r`n", "`n"

$RustService = (@'
[Unit]
Description=RemoteControl Signaling and Relay Server (Rust Static Edition)
After=network.target

[Service]
Type=simple
WorkingDirectory=/opt/rc-server-rust
Environment="RC_BIND_HOST=0.0.0.0"
Environment="RC_SIGNAL_PORT=21116"
Environment="RC_RELAY_PORT=21117"
Environment="RC_HTTP_PORT=21115"
Environment="RC_RELAY_SECRET=change-me-in-production"
ExecStart=/opt/rc-server-rust/rc-server-rust
Restart=always
RestartSec=3
LimitNOFILE=65535

[Install]
WantedBy=multi-user.target
'@) -replace "`r`n", "`n"

[System.IO.File]::WriteAllText("$RustPkgDir\start.sh", $RustStartSh, $Utf8NoBom)
[System.IO.File]::WriteAllText("$RustPkgDir\stop.sh", $RustStopSh, $Utf8NoBom)
[System.IO.File]::WriteAllText("$RustPkgDir\rc-server-rust.service", $RustService, $Utf8NoBom)

# Copy Java executable Spring Boot JAR
Copy-Item "$RootDir\server-java\rc-web\target\rc-web-1.0.0.jar" "$JavaPkgDir\rc-web-1.0.0.jar" -Force

$JavaStartSh = (@'
#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"

export RC_BIND_HOST="${RC_BIND_HOST:-}"
export RC_SIGNAL_PORT="${RC_SIGNAL_PORT:-21116}"
export RC_RELAY_PORT="${RC_RELAY_PORT:-21117}"
export RC_HTTP_PORT="${RC_HTTP_PORT:-21115}"
# Leave RC_RELAY_SECRET / RC_AUTH_SECRET unset to auto-generate and persist strong random secrets on first run
if [ -n "${RC_RELAY_SECRET:-}" ]; then export RC_RELAY_SECRET; fi
if [ -n "${RC_AUTH_SECRET:-}" ]; then export RC_AUTH_SECRET; fi
JAVA_OPTS="${JAVA_OPTS:--Xms256m -Xmx512m -XX:+UseG1GC}"

mkdir -p logs
nohup java $JAVA_OPTS -jar rc-web-1.0.0.jar > logs/stdout.log 2>&1 &
echo $! > rc-server-java.pid
echo "rc-server-java started (PID=$(cat rc-server-java.pid)) | Signal=${RC_SIGNAL_PORT} (TCP/UDP) | Relay=${RC_RELAY_PORT} (TCP) | HTTP=${RC_HTTP_PORT}"
'@) -replace "`r`n", "`n"

$JavaStopSh = (@'
#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
if [ -f rc-server-java.pid ]; then
    PID=$(cat rc-server-java.pid)
    kill "$PID" 2>/dev/null || true
    rm -f rc-server-java.pid
    echo "rc-server-java stopped (PID=$PID)"
else
    pkill -f "rc-web-1.0.0.jar" 2>/dev/null || true
    echo "rc-server-java stop signal sent"
fi
'@) -replace "`r`n", "`n"

$JavaService = (@'
[Unit]
Description=RemoteControl Signaling and Relay Server (Java 21 Edition)
After=network.target

[Service]
Type=simple
WorkingDirectory=/opt/rc-server-java
Environment="RC_SIGNAL_PORT=21116"
Environment="RC_RELAY_PORT=21117"
Environment="RC_HTTP_PORT=21115"
Environment="RC_RELAY_SECRET=change-me-in-production"
ExecStart=/usr/bin/java -Xms256m -Xmx512m -jar /opt/rc-server-java/rc-web-1.0.0.jar
Restart=always
RestartSec=5
LimitNOFILE=65535

[Install]
WantedBy=multi-user.target
'@) -replace "`r`n", "`n"

[System.IO.File]::WriteAllText("$JavaPkgDir\start.sh", $JavaStartSh, $Utf8NoBom)
[System.IO.File]::WriteAllText("$JavaPkgDir\stop.sh", $JavaStopSh, $Utf8NoBom)
[System.IO.File]::WriteAllText("$JavaPkgDir\rc-server-java.service", $JavaService, $Utf8NoBom)

Write-Host "==> [4/4] Creating .tar.gz Linux archives..." -ForegroundColor Cyan
Push-Location $DistLinux
try {
    tar -czf "rc-server-rust-linux-amd64.tar.gz" "rc-server-rust-linux-amd64"
    tar -czf "rc-server-java-linux.tar.gz" "rc-server-java-linux"
} finally {
    Pop-Location
}

Write-Host "==> Done! Linux server packages generated in: $DistLinux" -ForegroundColor Green
Get-ChildItem -Recurse $DistLinux | Select-Object FullName, Length
