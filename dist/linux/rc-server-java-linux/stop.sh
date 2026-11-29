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