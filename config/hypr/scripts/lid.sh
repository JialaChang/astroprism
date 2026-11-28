#!/usr/bin/env bash
# Lid switch in keep-awake's lid mode; otherwise logind suspends and this does nothing.

set -uo pipefail

~/.config/waybar/scripts/keep-awake.sh lid-held || exit 0

panel() { hyprctl dispatch "hl.dsp.dpms({ action = \"$1\", monitor = \"eDP-1\" })"; }

case ${1:-} in
close)
  loginctl lock-session
  # DPMS right after hyprlock starts can hang Hyprland.
  sleep 1
  # Skipped if reopened during the wait.
  grep -q closed /proc/acpi/button/lid/*/state && panel off
  ;;
open) panel on ;;
esac
