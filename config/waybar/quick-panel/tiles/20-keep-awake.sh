#!/usr/bin/env bash
set -uo pipefail
# quick-panel tile: keep the machine from dimming, locking or suspending.

exec "$HOME/.config/waybar/scripts/keep-awake.sh" "${1:-status}"
