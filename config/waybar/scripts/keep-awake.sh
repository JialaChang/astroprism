#!/usr/bin/env bash
set -uo pipefail
# Author: JialaChang
# Hold a systemd idle+sleep inhibitor so hypridle never dims, locks or suspends.

PID_FILE="${XDG_RUNTIME_DIR:-/tmp}/keep-awake.pid"
# Second inhibitor: logind ignores "sleep" locks on lid close.
LID_PID_FILE="${XDG_RUNTIME_DIR:-/tmp}/keep-awake-lid.pid"
# custom/nix's "signal"
BAR_SIGNAL=8

held() {
    [ -f "$1" ] && kill -0 "$(cat "$1")" 2>/dev/null
}

is_on() { held "$PID_FILE"; }

has_lid() { compgen -G '/proc/acpi/button/lid/*' >/dev/null; }

# hold <pid file> <what>
hold() {
    # exec keeps the pid the inhibitor's own, so killing it drops the lock.
    setsid bash -c 'echo $$ >"$1"; exec systemd-inhibit --what="$2" \
        --who=quick-panel --why="Keep awake" sleep infinity' _ "$1" "$2" \
        </dev/null >/dev/null 2>&1 &
    # Wait for the pid file so the status that follows is accurate.
    for _ in $(seq 20); do
        held "$1" && break
        sleep 0.05
    done
}

release() {
    held "$1" && kill "$(cat "$1")"
    rm -f "$1"
}

# Tile JSON for quick-panel; "extra" is the lid button.
status() {
    local icon="󰛊" sub="Off" active=false extra="" lid=false
    if is_on; then
        icon="󰅶" sub="On" active=true
        if has_lid; then
            held "$LID_PID_FILE" && lid=true sub="On · lid"
            extra=",\"extra\":{\"icon\":\"󰌢\",\"active\":$lid}"
        fi
    fi
    echo "{\"icon\":\"$icon\",\"label\":\"Keep awake\",\"sub\":\"$sub\",\"active\":$active$extra}"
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
        release "$LID_PID_FILE"
        release "$PID_FILE"
    else
        hold "$PID_FILE" idle:sleep
    fi
    pkill -RTMIN+"$BAR_SIGNAL" waybar
}

# Lid close keeps running too; only while keep-awake is on.
toggle_lid() {
    if held "$LID_PID_FILE"; then
        release "$LID_PID_FILE"
    elif is_on && has_lid; then
        hold "$LID_PID_FILE" handle-lid-switch
    fi
}

case "${1:-status}" in
status) status ;;
bar) bar ;;
toggle) toggle ;;
extra) toggle_lid ;;
lid-held) held "$LID_PID_FILE" ;;
*)
    echo "Usage: $0 {status|bar|toggle|extra|lid-held}" >&2
    exit 1
    ;;
esac
