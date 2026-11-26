#!/usr/bin/env bash
set -uo pipefail
# Author: JialaChang
# Hold a systemd idle+sleep inhibitor so hypridle never dims, locks or suspends.

PID_FILE="${XDG_RUNTIME_DIR:-/tmp}/keep-awake.pid"
# custom/nix's "signal"
BAR_SIGNAL=8

is_on() {
    [ -f "$PID_FILE" ] && kill -0 "$(cat "$PID_FILE")" 2>/dev/null
}

# Tile JSON for quick-panel
status() {
    if is_on; then
        echo '{"icon":"󰅶","label":"Keep awake","sub":"On","active":true}'
    else
        echo '{"icon":"󰛊","label":"Keep awake","sub":"Off","active":false}'
    fi
}

# Waybar JSON for the Arch icon
bar() {
    if is_on; then
        echo '{"text":"󰣇","class":"awake"}'
    else
        echo '{"text":"󰣇","class":""}'
    fi
}

toggle() {
    if is_on; then
        kill "$(cat "$PID_FILE")"
        rm -f "$PID_FILE"
    else
        # exec keeps the pid the inhibitor's own, so killing it drops the lock.
        setsid bash -c 'echo $$ >"$1"; exec systemd-inhibit --what=idle:sleep \
            --who=quick-panel --why="Keep awake" sleep infinity' _ "$PID_FILE" \
            </dev/null >/dev/null 2>&1 &
        # Wait for the pid file so the status that follows is accurate.
        for _ in $(seq 20); do
            is_on && break
            sleep 0.05
        done
    fi
    pkill -RTMIN+"$BAR_SIGNAL" waybar
}

case "${1:-status}" in
status) status ;;
bar) bar ;;
toggle) toggle ;;
*)
    echo "Usage: $0 {status|bar|toggle}" >&2
    exit 1
    ;;
esac
