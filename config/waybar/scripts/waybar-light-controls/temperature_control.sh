#!/usr/bin/env bash
set -uo pipefail
# Author: JialaChang
# Screen color temperature through hyprsunset: scroll adjusts, click resets.

CONFIG="$HOME/.config/waybar/scripts/waybar-light-controls/default_values/default_temperature.conf"
# custom/temperature's "signal"
BAR_SIGNAL=10
MIN=4500
MAX=7500
DEFAULT=6500
STEP=100

MODE="${1:-status}"

temperature=$(<"$CONFIG")

case "$MODE" in
    up)    temperature=$((temperature + STEP)) ;;
    down)  temperature=$((temperature - STEP)) ;;
    reset) temperature=$DEFAULT ;;
esac

[ "$temperature" -gt "$MAX" ] && temperature=$MAX
[ "$temperature" -lt "$MIN" ] && temperature=$MIN
echo "$temperature" > "$CONFIG"

# Pushed on status too, so a waybar restart re-syncs the daemon with the stored value.
hyprctl hyprsunset temperature "$temperature" >/dev/null 2>&1

# Icon ramp spans MIN..DEFAULT, so anything neutral or cooler keeps the plain sun.
pct=$(( (temperature - MIN) * 100 / (DEFAULT - MIN) ))
[ "$pct" -gt 100 ] && pct=100

printf '{"percentage":%d,"tooltip":"Color temperature %dK"}\n' "$pct" "$temperature"

[ "$MODE" = status ] || pkill -RTMIN+"$BAR_SIGNAL" waybar
