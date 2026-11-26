#!/usr/bin/env bash
set -uo pipefail
# quick-panel tile: `status` prints {"icon","label","sub","active","close"}, `toggle` acts.
# Light/dark switch; closes the panel since the toggle restarts waybar.

THEME_TOGGLE="$HOME/.config/waybar/scripts/theme-toggle.sh"

case "${1:-status}" in
status)
    if [ "$(cat "$HOME/.cache/theme_mode" 2>/dev/null)" = "light" ]; then
        echo '{"icon":"󰖙","label":"Theme","sub":"Light","active":false,"close":true}'
    else
        echo '{"icon":"󰖔","label":"Theme","sub":"Dark","active":true,"close":true}'
    fi
    ;;
toggle) exec "$THEME_TOGGLE" toggle ;;
esac
