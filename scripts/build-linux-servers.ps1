param(
    [ValidateSet("all", "rust", "java")]
    [string]$ServerType = "all"
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$BuildRust = ($ServerType -eq "all" -or $ServerType -eq "rust")
$BuildJava = ($ServerType -eq "all" -or $ServerType -eq "java")

if ($BuildRust) {
    Write-Host "==> [1/4] Cross-compiling Rust Signaling & Relay Server for Linux (x86_64-unknown-linux-musl)..." -ForegroundColor Cyan
    Push-Location "$RootDir\server-rust"
    try {
        cargo build --release --target x86_64-unknown-linux-musl
        if ($LASTEXITCODE -ne 0) { throw "Rust Linux build failed" }
    } finally {
        Pop-Location
    }
}

if ($BuildJava) {
    Write-Host "==> [2/4] Building & Verifying Java Signaling & Relay Server (JDK 21 + Maven + PMD)..." -ForegroundColor Cyan
    Push-Location "$RootDir\server-java"
    try {
        mvn -B package verify
        if ($LASTEXITCODE -ne 0) { throw "Java server build/PMD failed" }
    } finally {
        Pop-Location
    }
}

Write-Host "==> [3/4] Assembling Linux deployment directories under dist/linux/ (ServerType=$ServerType)..." -ForegroundColor Cyan
$DistLinux = "$RootDir\dist\linux"
$RustPkgDir = "$DistLinux\rc-server-rust-linux-amd64"
$JavaPkgDir = "$DistLinux\rc-server-java-linux"
New-Item -ItemType Directory -Force -Path $DistLinux | Out-Null

# Write LF-encoded Linux scripts
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

if ($BuildRust) {
if (Test-Path $RustPkgDir) { Remove-Item -Recurse -Force $RustPkgDir }
New-Item -ItemType Directory -Force -Path $RustPkgDir | Out-Null

# Copy Rust static Linux binary
Copy-Item "$RootDir\server-rust\target\x86_64-unknown-linux-musl\release\rc-server-rust" "$RustPkgDir\rc-server-rust" -Force

$RustStartSh = (@'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
chmod +x ./rc-server-rust ./stop.sh 2>/dev/null || chmod +x ./rc-server-rust

# Always stop any lingering old instance cleanly before starting
if [ -x ./stop.sh ]; then
    ./stop.sh
fi

export RC_BIND_HOST="${RC_BIND_HOST:-0.0.0.0}"
export RC_SIGNAL_PORT="${RC_SIGNAL_PORT:-21116}"
export RC_RELAY_PORT="${RC_RELAY_PORT:-21117}"
export RC_HTTP_PORT="${RC_HTTP_PORT:-21115}"
# Leave RC_RELAY_SECRET / RC_AUTH_SECRET unset to auto-generate and persist strong random secrets on first run
if [ -n "${RC_RELAY_SECRET:-}" ]; then export RC_RELAY_SECRET; fi
if [ -n "${RC_AUTH_SECRET:-}" ]; then export RC_AUTH_SECRET; fi

mkdir -p logs
nohup ./rc-server-rust > logs/rc-server-rust.log 2>&1 &
PID=$!
echo "$PID" > rc-server-rust.pid

sleep 1
if kill -0 "$PID" 2>/dev/null; then
    echo "rc-server-rust started (PID=$PID) | HTTP/Web=${RC_HTTP_PORT} | Signal=${RC_SIGNAL_PORT} (TCP/UDP) | Relay=${RC_RELAY_PORT} (TCP)"
    echo "  Web Client : http://<server-ip>:${RC_HTTP_PORT}/web"
    echo "  Admin UI   : http://<server-ip>:${RC_HTTP_PORT}/admin"
else
    rm -f rc-server-rust.pid
    echo "ERROR: rc-server-rust exited immediately! Recent log:" >&2
    tail -n 30 logs/rc-server-rust.log >&2 || true
    exit 1
fi
'@) -replace "`r`n", "`n"

$RustStopSh = (@'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"

# If a systemd service is actively managing rc-server-rust, stop it first so it does not auto-restart
if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet rc-server-rust 2>/dev/null; then
    systemctl stop rc-server-rust 2>/dev/null || echo "WARN: rc-server-rust systemd service is active; run 'sudo systemctl stop rc-server-rust' if needed."
fi

collect_pids() {
    local list=""
    if [ -f rc-server-rust.pid ]; then
        local p
        p="$(tr -dc '0-9' < rc-server-rust.pid || true)"
        if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then
            list="$p"
        fi
    fi
    if command -v pgrep >/dev/null 2>&1; then
        local extra
        extra="$(pgrep -x rc-server-rust 2>/dev/null || true)"
        if [ -n "$extra" ]; then
            list="$list $extra"
        fi
    fi
    echo "$list" | tr ' ' '\n' | awk 'NF && !seen[$0]++' | tr '\n' ' '
}

PIDS="$(collect_pids)"
if [ -n "${PIDS// /}" ]; then
    echo "Stopping rc-server-rust (PIDs: $PIDS)..."
    kill $PIDS 2>/dev/null || true
    for _ in $(seq 1 25); do
        REMAIN="$(collect_pids)"
        if [ -z "${REMAIN// /}" ]; then
            break
        fi
        sleep 0.2
    done
    REMAIN="$(collect_pids)"
    if [ -n "${REMAIN// /}" ]; then
        echo "Force killing remaining rc-server-rust (PIDs: $REMAIN)..."
        kill -9 $REMAIN 2>/dev/null || true
        sleep 0.5
    fi
    echo "rc-server-rust stopped."
else
    echo "rc-server-rust is not running."
fi
rm -f rc-server-rust.pid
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
}

if ($BuildJava) {
if (Test-Path $JavaPkgDir) { Remove-Item -Recurse -Force $JavaPkgDir }
New-Item -ItemType Directory -Force -Path $JavaPkgDir | Out-Null

# Copy Java executable Spring Boot JAR
Copy-Item "$RootDir\server-java\rc-web\target\rc-web-1.0.0.jar" "$JavaPkgDir\rc-web-1.0.0.jar" -Force

$JavaStartSh = (@'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
chmod +x ./stop.sh 2>/dev/null || true

# Always stop any lingering old instance cleanly before starting
if [ -x ./stop.sh ]; then
    ./stop.sh
fi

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
PID=$!
echo "$PID" > rc-server-java.pid

sleep 2
if kill -0 "$PID" 2>/dev/null; then
    echo "rc-server-java started (PID=$PID) | HTTP/Web=${RC_HTTP_PORT} | Signal=${RC_SIGNAL_PORT} (TCP/UDP) | Relay=${RC_RELAY_PORT} (TCP)"
    echo "  Web Client : http://<server-ip>:${RC_HTTP_PORT}/web"
    echo "  Admin UI   : http://<server-ip>:${RC_HTTP_PORT}/admin"
else
    rm -f rc-server-java.pid
    echo "ERROR: rc-server-java exited immediately! Recent log:" >&2
    tail -n 30 logs/stdout.log >&2 || true
    exit 1
fi
'@) -replace "`r`n", "`n"

$JavaStopSh = (@'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"

if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet rc-server-java 2>/dev/null; then
    systemctl stop rc-server-java 2>/dev/null || echo "WARN: rc-server-java systemd service is active; run 'sudo systemctl stop rc-server-java' if needed."
fi

collect_pids() {
    local list=""
    if [ -f rc-server-java.pid ]; then
        local p
        p="$(tr -dc '0-9' < rc-server-java.pid || true)"
        if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then
            list="$p"
        fi
    fi
    if command -v pgrep >/dev/null 2>&1; then
        local extra
        extra="$(pgrep -f "rc-web-1.0.0.jar" 2>/dev/null || true)"
        if [ -n "$extra" ]; then
            list="$list $extra"
        fi
    fi
    echo "$list" | tr ' ' '\n' | awk 'NF && !seen[$0]++' | tr '\n' ' '
}

PIDS="$(collect_pids)"
if [ -n "${PIDS// /}" ]; then
    echo "Stopping rc-server-java (PIDs: $PIDS)..."
    kill $PIDS 2>/dev/null || true
    for _ in $(seq 1 30); do
        REMAIN="$(collect_pids)"
        if [ -z "${REMAIN// /}" ]; then
            break
        fi
        sleep 0.2
    done
    REMAIN="$(collect_pids)"
    if [ -n "${REMAIN// /}" ]; then
        echo "Force killing remaining rc-server-java (PIDs: $REMAIN)..."
        kill -9 $REMAIN 2>/dev/null || true
        sleep 0.5
    fi
    echo "rc-server-java stopped."
else
    echo "rc-server-java is not running."
fi
rm -f rc-server-java.pid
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
}

Write-Host "==> [4/4] Creating .tar.gz Linux archives..." -ForegroundColor Cyan
Push-Location $DistLinux
try {
    if ($BuildRust) {
        tar -czf "rc-server-rust-linux-amd64.tar.gz" "rc-server-rust-linux-amd64"
    }
    if ($BuildJava) {
        tar -czf "rc-server-java-linux.tar.gz" "rc-server-java-linux"
    }
} finally {
    Pop-Location
}

Write-Host "==> Done! Linux server packages generated in: $DistLinux" -ForegroundColor Green
Get-ChildItem -Recurse $DistLinux | Select-Object FullName, Length
