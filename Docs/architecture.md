# Architecture

Installation is in the [README](../README.md); the root-only pieces no deploy can write are in
[manual-setup.md](manual-setup.md).

## Scripts

All three share `Scripts/msg.sh`, which gives them makepkg-style output and sends warnings and
errors to stderr.

| Script | What it does |
|---|---|
| `deploy.sh backup` | Copies every target to `*.backup`; run it before `deploy` if you want a safety copy |
| `deploy.sh build` | Compiles `programs/mpris-popup`, `programs/quick-panel` and `programs/volume-popup` (cargo) and `programs/scrollstitch` (go); each is stamped with a hash of its sources and build command, so an unchanged tree skips the compiler |
| `deploy.sh deploy [profile]` | `build`, then repo → system: configs into `~/.config`, the built binaries and `local/bin/` into `~/.local/bin`, dotfiles into `~`, the host profile on top, then reload Hyprland and swaync and restart hypridle and waybar |
| `sync.sh` | System → repo: pulls `~/.config` and the shell rc files back (needs `rsync`) and re-exports package lists. Run it before committing; `local/bin/` is left out on purpose — see below |
| `pkg.sh export` | Writes explicitly-installed packages to `Packages/<profile>/` (debug pkgs excluded) |
| `pkg.sh install` | `pacman -Syu`, then this profile's lists; failures go to `Packages/pkg-failed.txt` |

> Both directions use `rsync --delete`, so directories are replaced rather than merged (build output
> like `target/` is skipped). Generated colors and the deployed `host.*` files are excluded instead,
> their tracked copies living in [`config/hosts/`](../config/hosts/README.md).  
> `local/bin/` is deploy-only: edit those scripts in the repo, since `sync.sh` never pulls them back
> and the next `deploy` overwrites a live edit.  
> Build stamps live in `.deploy-stamps/`; delete it to force a rebuild.

## Dynamic theming

The whole desktop is re-colored from the current wallpaper:

```
wallset (rofi picker with previews, then a color-strategy row)
  └─ wallset-backend <image> [--prefer strategy]
       ├─ awww img …                  # animated wallpaper switch
       ├─ matugen image … --mode … --prefer …   # generate colors from the image
       │    └─ templates → hyprland, hyprlock, kitty, rofi, waybar, swaync, btop,
       │                   starship, fastfetch, GTK 3/4, hyprexpose
       ├─ restart waybar, reload swaync
       └─ remembers wallpaper in ~/.cache/last_wallpaper
```

- Templates live in `config/matugen/templates/`, wired to their targets in `config/matugen/config.toml`.
- `theme-toggle.sh` re-runs matugen in the other mode on the last wallpaper.
- `~/.cache/theme_mode` and `theme_prefer` hold the mode and the `--prefer` strategy; both scripts
  read and write them, so changing a wallpaper never resets the light/dark choice or the reverse.

## Notifications

swaync is themed from the same matugen run (`themes/matugen-nc/`), with per-host font sizes and
margins in `host.css`. `scripts/autoclose.sh` closes the panel once the cursor has been outside it
for three seconds: it subscribes to `swaync-client -s`, and while the panel is open it compares the
cursor against the panel's rectangle, derived from the layer geometry, `control-center-width` and
`gaps_out`. A `flock` on a file in `$XDG_RUNTIME_DIR` keeps a second copy from starting.

The bar's bell (`custom/swaync`) follows `swaync-client -swb`: its `alt` picks one of four icons (no
notifications, some, Do Not Disturb, DND with some waiting) and its `class` the colour. Left click opens
the panel, right click toggles DND.

## Waybar MPRIS popup

A GTK popup with cover art and playback controls, in Rust under `programs/mpris-popup/` (`art`,
`audio`, `mpris`, `ui`). `deploy.sh` builds it and installs it to `~/.local/bin/mpris-popup`, which waybar's
`on-click` runs.

Every player is listed with one `playerctl -a` call. The main card shows the playing one (playerctld's
order alone can rank a paused player first); the others sit below as compact rows, and clicking one pins
it to the card. State is signal-driven: `PropertiesChanged` and `Seeked` from any MPRIS sender, plus
`NameOwnerChanged` for players coming and going. Signal bursts coalesce into one refresh and seek drags
are debounced, because every `playerctl` call is a fork that would otherwise block the GTK main loop.
Cover art is fetched off-thread with a timeout and a size cap.

Volume is per app, not MPRIS `Volume` (which Firefox ignores): `audio.rs` finds the player's PipeWire
streams through `pactl`, by bus PID or else by app name, and `pactl subscribe` keeps the slider in step
with outside changes. The slider lives in a second layer surface beside the popup, because a GTK3
Popover can't draw outside its parent window.

The controls follow M3 Expressive: play/pause is a circle while paused and a squircle while playing, and
buttons squish to a smaller radius while pressed, all as CSS transitions on `border-radius`. The cover's
corners morph the same way (rounder while playing), but GTK3 CSS can't clip a `GtkImage`, so `art.rs`
keeps the unrounded cover and re-rounds it on a 16 ms timer with an ease-out-back curve.

## Waybar quick panel

Clicking the Arch icon (`custom/nix`) opens a quick-settings panel, in Rust under `programs/quick-panel/`.
`deploy.sh` builds it and installs it to `~/.local/bin/quick-panel`; a second click closes it, as does
moving the pointer away for three seconds or pressing Esc. A header shows the host name and uptime, with a
power button that opens the rofi powermenu. Below it the tiles sit two per row as M3 Expressive pills: an
icon bubble, then a label over a state line; an active tile and its bubble morph from pill to squircle.

Tiles are not compiled in. Each executable in `config/waybar/quick-panel/tiles/` is one tile, ordered by
file name. The panel runs `<tile> status`, which prints
`{"icon": "…", "label": "…", "sub": "…", "active": bool, "close": bool}` (`sub` is the optional state
line, e.g. "On" or "Dark"), and runs `<tile> toggle` on click. An optional
`"extra": {"icon": "…", "active": bool}` puts a small button on the tile's right end that runs
`<tile> extra`. Actions run off the GTK main loop and the tile re-reads its status when one exits.
`close: true` means the panel closes and the toggle runs detached in its own session, for actions like the
theme switch that restart waybar. To add a feature, drop a new script in that directory; no rebuild is
needed.

Keep-awake (`config/waybar/scripts/keep-awake.sh`) holds a `systemd-inhibit --what=idle:sleep`, which
hypridle honours, so the screen is not dimmed or locked and the machine does not suspend. While the
inhibitor is held, the Arch icon turns `@tertiary` (it is refreshed by `signal: 8`); the icon has no
tooltip, so the colour is the only sign.

Closing the lid still suspends, because logind ignores `sleep` inhibitors for it. On a machine with a lid
the tile gets an extra button that holds a second `handle-lid-switch` inhibitor; it is released when
keep-awake is turned off. While it is held, Hyprland's lid binds run `config/hypr/scripts/lid.sh`, which
locks and blanks the internal panel on close and wakes it on open.

Media is paused only before suspend (`presleep.sh`); locking by hand, on idle or on lid close leaves it
playing.

## Waybar volume popup

Left-clicking the volume module opens `programs/volume-popup/`; right-click still opens pavucontrol, and
the module has no tooltip. The popup shows the default sink's name and level over a capsule slider,
capped at 100% like the bar's scroll. It talks to `wpctl` and follows outside changes through
`pactl subscribe`. Sends are debounced, and change events that arrive mid-drag or just after its own send
are ignored so they don't fight the drag. It centres itself under the cursor (`hyprctl cursorpos`), so it
lands under the module on either host without a per-host margin.

The capsule is drawn with cairo in `capsule.rs`, not a `GtkScale`. The fill is the level and never gets
narrower than the speaker circle at its left end, which toggles mute when clicked. Scrolling moves it 1%
per notch, and touchpad deltas are summed into notches. While dragged it swells from 22 to 28 px with a
spring and a soft glow, animated on the frame clock. CSS couldn't do this: animating `min-height`
relayouts every frame (choppy, and the overshoot resized the window), and a `box-shadow` swell left a seam
at the old edge with the glow clipped square. The drawing area reserves room for the swell and glow, so
the window never resizes. Colours are looked up from the `@define-color` palette that `volume-popup.css`
imports, so they follow matugen.

## Waybar styling notes

- `custom/*` modules: waybar sets `:hover` on the module's box, but the `#custom-name` id sits on the
  label inside it, and GTK3 doesn't pass hover down. Style hover as `box:hover > #custom-name`.
- A `/*` inside a CSS comment (e.g. writing `custom/*`) is a parse error in GTK, and the whole
  stylesheet fails to load, which takes waybar down with it.
- The GTK theme falls back to the built-in Adwaita (`adw-gtk3` isn't installed), and its `button:hover`
  adds a text shadow that reads as blur. The popups' CSS resets `text-shadow` and `-gtk-icon-shadow`.

## Waybar workspaces

The module is `ext/workspaces` (ext-workspace-v1), not `hyprland/workspaces`: the latter's clicks send
Hyprland's legacy `dispatch workspace N` string, which the Lua config provider rejects as a syntax
error. It has no `persistent-workspaces` option, so workspaces 1–5 are kept alive by persistent
`workspace_rule`s in `hyprland.lua`.

## Screenshot applet

A rofi menu; shots land in `~/Pictures/Screenshots` and on the clipboard. The screen is frozen with
`hyprpicker` before the menu opens, so hover states survive into the shot, and an empty file from a
failed `grim` is deleted rather than reported as saved.

- Desktop / window / area / timed shots via grim + slurp.
- **Scroll capture** — record a region, scroll, open the menu again to stop. ffmpeg pipes the
  recording in as raw RGBA to `scrollstitch`, a Go tool in `programs/scrollstitch/` installed to
  `~/.local/bin`, which overlaps the frames into one tall PNG.
- **Screen recording** — toggle a region recording, saved to `~/Videos/Screencasts`.

`scrollstitch` reports on stderr which frames it placed and which it dropped — visible from a terminal
(`screenshot --opt5`), lost on a keybind launch. Its matcher is covered by `stitch_test.go`
(`go test ./...` in the tool's directory).

## GPU power

On the laptop the dGPU stays in runtime D3 unless something asks for it. The userspace half needs no
root:

- `config/uwsm/env-hyprland` — points the compositor at the iGPU and hides the NVIDIA EGL vendor and
  Vulkan ICD, so nothing loads the driver just by probing
- `local/bin/gpu-mode` — `igpu` (default) / `hybrid`, takes effect on re-login
- `local/bin/prime-run` — hands the NVIDIA libraries back to one app
- `config/waybar/scripts/gpu.sh` — reads `runtime_status` from sysfs before calling `nvidia-smi`,
  because querying a sleeping GPU wakes it

Idle draw: ~9.6 W, against ~15 W with the dGPU awake. The half that needs root — keeping SDDM's X
server off the card — is in [manual-setup.md](manual-setup.md).
