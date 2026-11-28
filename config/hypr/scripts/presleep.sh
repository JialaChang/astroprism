#!/usr/bin/env bash
# hypridle's before_sleep_cmd: pause media, lock, then blank the screen so resume stays dark until relock.sh.

set -uo pipefail

# Timeout: a stuck player must not delay the lock.
command -v playerctl >/dev/null && timeout 2 playerctl pause 2>/dev/null

loginctl lock-session

# DPMS right after hyprlock starts can hang Hyprland.
sleep 1

hyprctl dispatch 'hl.dsp.dpms({ action = "off" })'
