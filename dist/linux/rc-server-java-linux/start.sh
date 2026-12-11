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