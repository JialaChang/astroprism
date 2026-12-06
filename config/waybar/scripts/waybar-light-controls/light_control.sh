#!/usr/bin/env bash
set -uo pipefail
# Author: JialaChang
# Screen gamma through hyprsunset: scroll adjusts, click resets.

CONFIG="$HOME/.config/waybar/scripts/waybar-light-controls/default_values/default_light.conf"
# custom/light's "signal"
BAR_SIGNAL=9
MIN=20
DEFAULT=100
STEP=5

MODE="${1:-status}"

light=$(<"$CONFIG")

case "$MODE" in
    up)    light=$((light + STEP)) ;;
    down)  light=$((light - STEP)) ;;
    reset) light=$DEFAULT ;;
esac

[ "$light" -gt "$DEFAULT" ] && light=$DEFAULT
[ "$light" -lt "$MIN" ] && light=$MIN
echo "$light" > "$CONFIG"

# Pushed on status too, so a waybar restart re-syncs the daemon with the stored value.
hyprctl hyprsunset gamma "$light" >/dev/null 2>&1

printf '{"percentage":%d,"tooltip":"Gamma %d%%"}\n' "$light" "$light"

[ "$MODE" = status ] || pkill -RTMIN+"$BAR_SIGNAL" waybar
