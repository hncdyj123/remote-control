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
