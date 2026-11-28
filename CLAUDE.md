# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repo is

Personal Arch Linux + Hyprland dotfiles ("astroprism"). It's a config repo with four small compiled
helper programs embedded in it, not an application. Most "code" here is shell scripts, Lua/JSONC/TOML
config, and templates — the Rust and Go tools under `programs/` are the exception.

## Commands

```sh
./Scripts/deploy.sh backup           # back up existing ~/.config targets as *.backup
./Scripts/deploy.sh build            # compile mpris-popup + quick-panel + volume-popup (cargo) + scrollstitch (go) if sources changed
./Scripts/deploy.sh deploy [profile] # build, then repo -> system (~/.config, ~/.local/bin, dotfiles), then hyprctl reload
./Scripts/sync.sh                    # system -> repo: rsync configs back, then re-export package lists
./Scripts/pkg.sh export              # write explicitly-installed packages to Packages/<profile>/
./Scripts/pkg.sh install             # pacman -Syu + install this profile's package lists
```

Testing the Go tool (the only test suite in the repo):
```sh
cd programs/scrollstitch && go test ./...
```

There is no build/lint/test for the dotfiles themselves — "correctness" is verified by running
`deploy.sh deploy` and checking the resulting desktop, or by reading the shell/Lua directly.

## Architecture

**Deploy/sync is one-directional and mirrored.** `deploy.sh` pushes repo → system with `rsync -a --delete`
(whole-directory replace, not merge); `sync.sh` pulls system → repo the same way. Each excludes what the
other writes, so round-tripping doesn't clobber generated or host-specific files:
- matugen's generated color files (`colors`, `colors.css`, `clock.jsonc`) are deploy-time exclusions —
  deploy.sh keeps whatever matugen already put there instead of overwriting with repo state.
- `host.*` files (see below) are deploy output; `sync.sh` excludes them so syncing back doesn't
  overwrite the profile templates in `config/hosts/`.

**Host profiles replace per-machine branches.** The desktop and laptop share a hostname, so the active
profile is stored in `~/.config/astroprism-host` (see `Scripts/host.sh`), not detected. Machine-specific
values (font sizes, gaps, waybar modules) live in `config/hosts/<profile>/` as templates; `deploy_host()`
in `deploy.sh` copies them into place as `host.lua`/`host.jsonc`/`host.css`/etc., which the main configs
`source`/include. `Packages/<profile>/` is keyed off the same profile, so package export/install stays
per-machine. To add a machine: copy an existing `config/hosts/<profile>/` dir and `deploy.sh deploy
<newprofile>`.

**Builds are content-hash-stamped.** `build()` in `deploy.sh` hashes every source file under a tool's
dir (excluding `target`/`.git`/`node_modules`) plus the build command itself, and skips recompiling if
the stamp in `.deploy-stamps/<label>` already matches. Delete `.deploy-stamps/` to force a rebuild.

**Dynamic theming pipeline**: `wallset` (rofi picker) → `wallset-backend <image>` → `awww img` (wallpaper)
+ `matugen image` (colors) → templates in `config/matugen/templates/` render into hyprland, kitty, rofi,
waybar, swaync, btop, starship, GTK 3/4, hyprexpose configs (wired up in `config/matugen/config.toml`) →
waybar restarted, swaync reloaded, wallpaper path cached in `~/.cache/last_wallpaper`. Everything matugen
writes is generated, never tracked; the templates are the source of truth.
`config/waybar/scripts/theme-toggle.sh` re-runs matugen in light/dark on the last wallpaper, tracking mode
in `~/.cache/theme_mode`.

**Four embedded compiled tools** in `programs/`, each built by `deploy.sh` (binary gitignored) and
installed to `~/.local/bin/` — only the binary is deployed, the source stays in the repo:
- `programs/mpris-popup/` (Rust/cargo) — the waybar MPRIS click popup; waybar's `on-click` runs
  `~/.local/bin/mpris-popup`.
- `programs/quick-panel/` (Rust/cargo) — quick-settings grid opened by the waybar Arch icon. Tiles are
  drop-in scripts in `config/waybar/quick-panel/tiles/` (`status` prints JSON, `toggle` acts, optional `extra` button); add a
  feature by adding a script, no rebuild.
- `programs/volume-popup/` (Rust/cargo) — default-sink volume + mute popup on the waybar volume module's
  left click (right click is pavucontrol); positions itself under the cursor. Its capsule slider is
  cairo-drawn in `capsule.rs` (GTK3 CSS couldn't animate it smoothly).
- `programs/scrollstitch/` (Go) — stitches scroll-capture video frames into one tall PNG.
  Screenshot applet pipes a screen recording through ffmpeg as raw RGBA into this tool. Its frame matcher
  is covered by `stitch_test.go`.

**Waybar workspaces module note**: uses `ext/workspaces` (ext-workspace-v1 protocol), not
`hyprland/workspaces` — the latter's clicks send a legacy dispatch string the Lua Hyprland config rejects.
Since `ext/workspaces` has no `persistent-workspaces` option, workspaces 1–5 are instead kept alive via
persistent `workspace_rule`s in `config/hypr/hyprland.lua`.

**Hyprland config is Lua**, not the usual hyprlang — `config/hypr/hyprland.lua`.

## Conventions

**Comments**: one short line, two at most. Say what is non-obvious about the current code, not what an
earlier version did. Section dividers are `# --- label ---`.

**Before every commit**, check whether the change makes any doc stale: `README.md`, `Docs/architecture.md`,
`Docs/manual-setup.md`, `config/hosts/README.md` and this file.

**Commits**:
- Propose the split before committing.
- Subject is `type(scope): summary` in lowercase (`feat`, `fix`, `docs`, `chore`, `refactor`); scope is
  optional.
- Body is a bullet list of the key changes, just enough to tell what changed. No filler, prose paragraphs
  or "Also:".
- Changes under `Packages/` are exports: include them in a commit without listing them in its message.
