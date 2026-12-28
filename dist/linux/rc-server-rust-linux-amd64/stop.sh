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
