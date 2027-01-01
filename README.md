<div align="center">

# linux-perch

**A lightweight Dynamic Island and optional glass dock for Linux (Wayland & X11). Pure Rust, zero GTK/WebView.**

[![CI](https://github.com/jaycee1285/linux-perch/actions/workflows/ci.yml/badge.svg)](https://github.com/jaycee1285/linux-perch/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Pure Rust](https://img.shields.io/badge/Rust-Pure%20Rust-orange)
![Wayland & X11](https://img.shields.io/badge/Display-Wayland%20%7C%20X11-2be4ea)

[John’s Perch guide and IPC reference](JOHN-README.md) · [English](README.md) · [Türkçe](README.tr.md)

<br>

![Closed Dynamic Island](docs/screenshots/closed.png)

</div>

`linux-perch` sits cleanly at the top edge of your Linux desktop as a compact hanging notch (or floating pill) showing the time, date, or currently playing track. Hover or click to expand into 15 built-in panels — music with wavy seek & synced lyrics, app/math search, AI shortcuts, calendar & natural-language reminders, todos, notes, weather/drives/timer, wallpapers, screenshots & local converter, file shelf, `/proc` task manager, screen time, clipboard history, notifications, and quick system controls — plus an optional **Glass Dock**.

- **Pure Rust & tiny.** Compiles to a single stripped release binary with zero GTK, Qt, Electron, or WebView runtime dependencies (`tiny-skia` + `cosmic-text` + `smithay-client-toolkit` + `x11rb` + `zbus`).
- **Dual Wayland + X11.** Automatically uses `zwlr_layer_shell_v1` on Wayland compositors and falls back transparently to X11 (EWMH + ARGB + XShape click-through).
- **Private by design.** No account, no telemetry. All data stays locally in `~/.config/linux-perch/` and `~/.local/share/linux-perch/`.
- **Bilingual (EN / TR).** Automatic locale detection and live switching between English and Türkçe, including natural-language reminders in both languages.

---

## Showcase

| | |
|---|---|
| **Music (MPRIS2 + LRCLIB)** — album art, wavy animated seek bar, volume, and optional synced lyrics.<br>![Music](docs/screenshots/music.png) | **Quick Controls** — PipeWire/PulseAudio volume, backlight brightness, battery, Wi-Fi, Bluetooth, Airplane, Night Light, Power Saver, DND.<br>![Controls](docs/screenshots/controls.png) |
| **Calendar & Reminders** — natural-language reminders in EN & TR (`"call mum 6pm"`, `"yarın 14:30 toplantı"`, `"10 dk sonra çay"`) + `.ics` feeds.<br>![Calendar](docs/screenshots/calendar.png) | **Search & Calculator** — `.desktop` fuzzy app launcher, built-in math evaluator (`sqrt`, `sin`, `cos`, `^`), home files, web query.<br>![Search](docs/screenshots/search.png) |
| **Widgets** — Open-Meteo weather, mounted drives, and countdown timer with live collapsed pill indicator.<br>![Widgets](docs/screenshots/widgets.png) | **Task Manager (`/proc`)** — zero-dependency CPU & RAM Catmull-Rom sparklines, sortable process list, and `SIGTERM` end task.<br>![Task Manager](docs/screenshots/taskmgr.png) |
| **Clipboard History** — up to 200 items via `wl-paste`/`xclip`/`xsel`, pin/unpin, instant search filter.<br>![Clipboard](docs/screenshots/clipboard.png) | **Notifications** — unified feed with unread badge count; automatically suppresses duplicate native desktop popups (GNOME, KDE, XFCE, Cinnamon, MATE, Dunst, SwayNC, Mako) and restores them on exit (toggle in **Settings → General** or `--keep-system-notifications`).<br>![Notifications](docs/screenshots/notifications.png) |
| **File Shelf** — drag-and-drop paths via Wayland `wl_data_device`, Copy/Move mode toggle.<br>![File Shelf](docs/screenshots/shelf.png) | **OSD Popups** — compact volume, brightness, mic, Caps Lock, battery, and reminder pills.<br>![OSD Popup](docs/screenshots/popup.png) |

### Optional Glass Dock (Off by Default)

`linux-perch` installs and starts with **Glass Dock off by default** so your existing desktop bar stays untouched. Toggle Glass Dock **ON / OFF anytime** directly inside the Island (**Settings → Dock**), set `[dock] enabled = true` in `config.toml`, or launch with `--dock`.

When Glass Dock is enabled, `linux-perch` **automatically hides your native desktop bar(s)** (Ubuntu/GNOME Dock, Dash to Dock, Dash to Panel, optional Hide Top Bar extension, and XFCE/Cinnamon/MATE/KDE panels) and **automatically restores them** the moment you toggle Glass Dock off or exit `linux-perch` (pass `--keep-system-bar` to keep both visible). On first run it **automatically imports pinned apps from your active desktop panel** (or anytime via **Settings → Dock → Import panel pins**). Click the **Start** grid icon on the dock to add/remove apps in the Launcher (`+` / `✓`), left-click an active running app icon to minimize/restore it, or **right-click** any icon or the dock background for quick actions (New Window, Minimize/Bring to Front, Pin/Unpin, Reorder, Close Window, and Dock Settings).

![Glass Dock](docs/screenshots/dock.png)

---

## Desktop & Compositor Support

| Environment | Protocol | Status | Notes |
|---|---|---|---|
| **Hyprland, Sway, Niri, River, Wayfire** | Wayland (`wlr-layer-shell`) | Full support | Overlay/Top layers, click-through `wl_surface` input region, exclusive zone |
| **KDE Plasma 6 (Wayland)** | Wayland (`wlr-layer-shell`) | Full support | Supports `zwlr_layer_shell_v1` natively |
| **COSMIC** | Wayland (`wlr-layer-shell`) | Full support | Native layer-shell support |
| **i3, bspwm, Openbox, XFCE, Cinnamon, MATE, KDE X11, Ubuntu X11** | X11 (`x11rb` + EWMH + XShape) | Full support | ARGB transparency, XRandR primary monitor, XShape click-through, fullscreen/maximize dodge |
| **GNOME Wayland (Mutter)** | XWayland fallback | Fallback | GNOME Mutter does not implement `zwlr_layer_shell_v1`; `--backend auto` falls back cleanly to XWayland/X11 |

---

## Installation

### SartWC quick start

This fork builds on [umutderler66/linux-perch](https://github.com/umutderler66/linux-perch). The [pinned release](https://github.com/jaycee1285/linux-perch/releases/tag/v0.1.0) packages the compact bar for x86_64 Linux. To launch alongside an existing notification daemon with DayLight on PATH, run

```sh
linux-perch --backend wayland --compact --daylight --no-dock --keep-system-notifications
```

Use `linux-perch msg modules` to open the panel strip and `linux-perch msg quit` to stop the bar.

### Pinned NixOS release

Run `./release.sh --package-only` for a local build. It uses the cached Cargo dependencies and a Nix shell on NixOS. The archive in `dist/` contains `bin/linux-perch`, a desktop entry, the default configuration, licensing and documentation. The script prints the release URL and the Nix SRI hash.

`./release.sh` publishes the local build to `jaycee1285/linux-perch`. It creates `v0.1.0` once and replaces the same `linux-perch-v0.1.0-linux-x86_64.tar.xz` asset on subsequent runs. It does not push source or move the tag. Keep the version and URL fixed in `tauri.nix` and update the hash when the binary or bundled files change.

Use `mkUnpack pname` with `pkgs.autoPatchelfHook` and include `pkgs.libxkbcommon` and `pkgs.stdenv.cc.cc.lib` in `buildInputs`. The staged executable uses the standard Linux loader until Nix patches it. Run `target/release/linux-perch` for local testing.

### Automatic One-Command Install

`./install.sh` automatically installs required system packages (`apt`, `dnf`, `pacman`, `zypper`), sets up Rust (`rustup default stable`) if missing, builds the release binary, installs `~/.local/bin/linux-perch` + `.desktop` entry, and adds `~/.local/bin` to your shell `PATH`. Glass Dock starts **off by default** and can be toggled on anytime from **Settings → Dock** (which automatically hides your native desktop bar and restores it when turned off):

```bash
git clone https://github.com/jaycee1285/linux-perch.git
cd linux-perch
./install.sh --run                    # install and launch Dynamic Island (Glass Dock off by default)
./install.sh --autostart --run        # install, autostart on login, and launch immediately
./install.sh --systemd                # or install/enable as a systemd --user service
```

### Common Commands & Useful Options

```bash
# Update from GitHub, rebuild, and restart
cd ~/linux-perch && git pull && ./install.sh --run

# Optional: install and start with Glass Dock enabled immediately (auto-hides native bar)
./install.sh --dock --run

# Optional: autostart on login with Glass Dock enabled
./install.sh --dock --autostart --run

# Try Glass Dock without hiding your native Ubuntu/desktop dock/panel
linux-perch --dock --keep-system-bar

# Manually restore a previously hidden native desktop dock/bar
linux-perch --restore-system-bar

# Uninstall linux-perch completely and restore the native desktop bar
./install.sh --uninstall
```

### Manual Cargo Build

```bash
sudo apt-get update && sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev curl xclip scrot
cargo build --release
./target/release/linux-perch
```

### Compact island on Wayland

On NixOS with Cargo installed, build and try the 16-second repeating preview.

```bash
nix-shell -p pkg-config libxkbcommon wayland --run 'cargo build --release --locked -j 4'
./target/release/linux-perch --backend wayland --compact-preview
```

Switch apps during the preview to check the live focus icon. RAM, swap, battery, time, Wi-Fi, Tailscale and NordVPN are simulated. Press Ctrl+C to quit.

For live memory, battery and time, run `./target/release/linux-perch --backend wayland --compact --no-dock --keep-system-notifications`. Each memory warning stays visible while usage exceeds 50%. The battery fill scales to the charge ceiling and the number shows actual charge. The focused icon requires the wlroots foreign-toplevel protocol. A grid stands in for missing icons.

Compact mode keeps the collapsed row visible in place of music, timer and popup content. Hover or click to open the panels. Compact mode skips loading Music, AI, Wallpapers and Screen Time even when listed. Tools keeps the converter and hides screenshot controls. The Wi-Fi icon appears on association, roaming to a different SSID or disconnection. Perch reads NetworkManager’s cached results with `nmcli` without triggering scans.

Compact mode reads local connection status with `tailscale status --json --peers=false` and `nordvpn status` when installed. The first confirmed reading is silent. Each change appears for three seconds. Checks use the system `timeout` utility and never change either connection.

| Indicator | Connected | Disconnected |
|---|---|---|
| Wi-Fi | Wireless arcs | Slashed arcs |
| Tailscale mesh access | Three linked nodes | Slashed nodes |
| NordVPN privacy | Green closed lock | Open lock |

The mesh symbol reflects this machine’s Tailscale state. It does not test a particular peer or SSH session.

To enable compact mode across launches, edit the existing `[island]` section in `~/.config/linux-perch/config.toml`.

```toml
[island]
compact = true
compact_clock = true
charge_ceiling = 80
show_wifi = true
show_mesh = true
show_privacy = true
follow_theme = true
```

With `follow_theme` enabled, compact mode reads `~/syncthing/theme-<hostname>.json` and follows atomic replacements. An invalid update keeps the last good colors. The hostname is lowercased. Set `BASE16_THEME_FILE` to override the path. Set `follow_theme` to false to use Perch’s own theme.

Set `icon_theme = "YAMIS"` under `[general]` for local monochrome SVGs in `~/.local/share/icons/YAMIS`. Compact app and tray icons fall back to the original icons when missing. Web searches open DuckDuckGo.

### Compact keyboard commands

Start the live compact island first. From another terminal, try `./target/release/linux-perch msg toggle`. A second compact launch reveals the running instance. The preview stays separate. Commands use the private `$XDG_RUNTIME_DIR/linux-perch.sock` socket.

The [SartWC keyboard fragment](packaging/sartwc-compact.xml) is optional. It assumes the release binary is on the compositor’s PATH. Merge individual keybinds into the existing keyboard section only when ready to switch.

| Suggested binding | Command | Effect |
|---|---|---|
| Alt+B | `linux-perch --compact --backend wayland --daylight --no-dock --keep-system-notifications` | Start or reveal |
| Alt+T | `linux-perch msg toggle` | Use arrows and Space to edit visibility, Enter to save or Escape to discard |
| Alt+N | `linux-perch msg pause-notifications` | Hide or resume banners while history and expiry timers continue |
| Alt+W | `linux-perch msg network` | Run `~/bin/fuzzelfi.sh` through Bash |
| Alt+V | `linux-perch msg wg` | Toggle NordVPN only. Wait for confirmed status before changing the lock |
| Alt+S | `linux-perch msg server` | Show server states. Enter or a number toggles a managed service. Tailscale is read-only |
| Super+Escape | `linux-perch msg power` | Open lock, suspend, reboot and shutdown. Numbers or Enter execute immediately |
| — | `linux-perch msg reveal` | Open the current panel |
| Alt+F | `linux-perch msg windows` | List Wayland windows. Press a displayed digit or use arrows and Enter to focus |
| Super+A | `linux-perch msg tray` | Browse tray items and menus. Enter opens, Left goes back, Space activates an app, Escape closes |
| Super+S | `linux-perch msg search` | Focus Search |
| Super+D | `linux-perch msg task-add` | Focus the task input |
| Super+N | `linux-perch msg scratchpad` | Focus the current Notes draft |
| — | `linux-perch msg append` | Append the draft to the configured file and show the result in Notes |
| Super+Space | `linux-perch msg modules` | Toggle the module strip. Tab advances, Shift+Tab goes back, Escape closes |
| Super+I | `linux-perch msg notifications` | Open notification history |
| Right Alt release | `linux-perch msg dismiss` | Mark notifications read and dismiss all Perch dropdowns |
| — | `linux-perch msg quit` | Stop the compact instance |

Power and server menus read `[power]` and `[[server.processes]]` from `~/.config/linux-perch/commands.toml`, falling back to the existing Ferritebar config when absent. These are trusted local shell commands. Opening Servers runs status checks. Service actions use the existing `serverbar-*.service` user units and honor explicit unit names.

### Tray and window selection

Compact mode joins an existing StatusNotifierWatcher and queues for ownership if it exits. With no watcher, Perch hosts the tray itself. The tray menu can activate real commands, including Exit. Registered tray apps stay beside the clock. Click an icon for its menu, or right-click to activate. Transcrust also has a separate status indicator. Recording shows a red dot, followed by processing, correction, insertion and a brief check. An error uses an exclamation mark. Returning to Ready clears the indicator. Passive state changes leave keyboard focus alone.

The Windows menu snapshots the compositor’s foreign toplevel handles when opened. Each page has eight numbered rows with the same 20×20 app icons as the compact bar. Reopen to refresh a changed list. Selecting a closed window does nothing. On SartWC with the [workspace query patch](packaging/sartwc-workspace-query.patch) the picker orders windows by workspace and shows membership beside each title. Existing v6 compositors get the flat list. The optional v7 interface uses the same handles as the compositor’s existing tiling protocol. Perch requests only workspace membership when opening the menu. It leaves placement, workspace changes and activation policy to SartWC.

### Optional DayLight and scratchpad export

Start with `--daylight` to have the task panel use `day-tui` on PATH. It uses the CLI’s vault selection, including `DAYLIGHT_TASKS_DIR`. Opening the panel reads Today (Now and Wrapped). Type a title and press Enter to capture it. For example, `laundry #house` adds the tag `house` to the task `laundry`. DayLight reuses a matching one-off Markdown task and merges tags. As in DayLight, tag names accept letters A–Z, digits, hyphens and underscores. Repeated tags ignore case. With the input empty, use Up or Down then Enter to complete an active task. Click a completed row to reopen it. To log time for today, select an active task with Up or Down and press L. Enter `25` or `25 folding` for minutes and an optional note. Enter saves through `day-tui --log-time`, Escape cancels. The refreshed row shows the minutes reported by DayLight. All writes go through DayLight. Omit the flag for Perch’s local checklist. Restart the existing compact instance to change backends.

In Notes, Ctrl+Enter or `linux-perch msg append` appends the current draft to `~/syncthing/scratchpad.md`. Each entry starts with the local date in `[MM-DD-YYYY]` format, followed by a blank line, the draft and a blank line. Each explicit append creates an entry, even for identical text. The local draft stays available. To override the destination, set `general.scratchpad_file` to a relative path under `~/syncthing` with an existing parent directory.

### Private verification

For a private compositor check with simulated services, run `python3 tools/check-compact.py target/release/linux-perch` with labwc or SartWC and wtype available on PATH. With Alacritty and lswt the test verifies same-app window targeting. With day-tui it also tests an isolated vault.

To include Transcrust, run `bash tools/build-tray-fixture.sh` with pkg-config and D-Bus development files available. It compiles the tray, icon and state modules from `~/repos/transcrust/src` with dummy channels. Run the check with `PERCH_TRAY_FIXTURE="$PWD/target/tray-fixture/debug/perch-tray-fixture"`. Repeat with `PERCH_WITH_FERRITEBAR=1` to start Ferritebar first on the private session bus.

---

## CLI Flags

| Flag | Description |
|---|---|
| `--backend auto\|wayland\|x11\|headless` | Force a display backend (`auto` tries Wayland first, then X11) |
| `--compact` | Show the compact island for this session |
| `--compact-preview` | Demonstrate simulated readings with a live focus icon |
| `--dock` / `--no-dock` | Override `[dock] enabled` for this session |
| `--keep-system-bar` / `--hide-system-bar` | Keep or force-hide the desktop's native dock/panel while Glass Dock is active |
| `--restore-system-bar` | Restore any previously hidden native desktop dock/panel and exit |
| `--keep-system-notifications` | Keep native desktop notification popups visible even while Island notifications are active |
| `--restore-system-notifications` | Restore any previously suppressed native notification popups and exit |
| `--settings` | Launch expanded directly on the Settings tab |
| `--check-env` | Print diagnostics (DE, Wayland/X11, MPRIS players, battery, CLI utilities) |
| `--print-default-config` | Print default `config.toml` |
| `--screenshots <DIR>` | Render all 12 showcase PNGs headlessly into `<DIR>` |
| `--install-autostart` / `--uninstall-autostart` | Manage `~/.config/autostart/linux-perch.desktop` (combine with `--dock` to autostart Glass Dock) |
| `--smoke-exit-ms <MS>` | Clean timed exit for headless/Xvfb CI smoke tests |

---

## What Goes Online

`linux-perch` makes **zero** background requests by default. External hosts are contacted only when you invoke or enable a specific feature (details in [PRIVACY.md](PRIVACY.md)):

| Feature | Service | Trigger |
|---|---|---|
| Weather widget | Open-Meteo (`open-meteo.com`) | Opening Widgets or clicking Refresh |
| Synced lyrics (off by default) | LRCLIB (`lrclib.net`) | Enabling `music.synced_lyrics = true` |
| Wallpapers Refresh | Picsum (`picsum.photos`) | Clicking Refresh inside Wallpapers |
| Calendar Feeds | Your `.ics` link | Populating `[calendar] ics_feeds` |

---

## Reporting Issues & Support

Found a bug or experiencing an issue? Open a report on the [GitHub Issues](https://github.com/jaycee1285/linux-perch/issues/new/choose) page.

When reporting a bug, please run the diagnostic command below and paste its output into your issue (along with any relevant errors from `/tmp/linux-perch.log`):

```bash
linux-perch --check-env
```

---

## Developer, Attribution & License

- **Developer:** [umutderler66](https://github.com/umutderler66)
- **Inspiration:** [Rover1218/PixelPerch](https://github.com/Rover1218/PixelPerch) (MIT) — clean-room native Linux implementation.
- **License:** MIT — see [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md).

### Module navigation and fonts

The top-level `panels` array in `~/.config/linux-perch/config.toml` controls which panels load and their tab order. Put it before the first section header. For example, this loads only tasks, Notes and Search.

```toml
panels = ["todo", "notes", "search"]
```

Omit the key to use the defaults. An explicit `panels = []` leaves Settings available. Unknown names are ignored. The recognized names are `music`, `search`, `ai`, `calendar`, `todo`, `notes`, `widgets`, `wallpapers`, `tools`, `shelf`, `taskmgr`, `screentime`, `clipboard`, `notifications` and `controls`.

Editing the file or using Settings → Tabs loads and unloads panels live. Removing a panel closes it if active, releases its state and stops its polling. Pending Notes and Screen Time writes are flushed first. In-flight operations can finish. Reordering retains the loaded panels. A malformed edit keeps the last valid configuration. Shortcuts for disabled panels do nothing. Removing Notifications stops monitoring and releases system popup suppression.

The compact bar, resource warnings, connection cues, tray, window picker and menus work independently of the list. An enabled dock still checks the battery and microphone when Controls is absent.

With compact Perch running, use `linux-perch msg modules` to grab keyboard focus. A second compact launch also opens the strip. Tab follows the top-level `panels` list and wraps, skipping Settings. This takes precedence over indentation in Notes. The server, power and visibility menus use Tab and Shift+Tab for their own rows.

In the existing `[general]` section of `~/.config/linux-perch/config.toml`, set the installed family and text scale. Changes reload automatically.

```toml
[general]
font_family = "IBM Plex Sans"
font_scale = 1.05
```

An empty or unavailable family uses Perch’s automatic selection. Scale defaults to 1.0 and is limited to 0.8–1.25. Panel and island dimensions stay fixed, so large text may truncate.

With the Notifications panel enabled, Perch monitors notification calls by default. To replace Mako in compact mode, enable `notifications.claim_daemon` and follow the [dropdown guide](JOHN-README.md#notification-dropdowns). Release Right Alt to dismiss the stack using the SartWC bindings.
