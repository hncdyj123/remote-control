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