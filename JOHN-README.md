# John’s Perch guide

This fork of [linux-perch](https://github.com/umutderler66/linux-perch) adds a compact Wayland bar for SartWC. The everyday view is **focused app · battery · time**. The dock stays off. Warnings and connection changes appear alongside that row without moving the focused app icon.

## Start here

With the Nix package installed, run `perch` or launch Perch from the desktop menu. The installed `linux-perch` alias still works. The config directory and IPC socket keep their original names. From another terminal, try these commands.

```sh
perch msg modules
perch msg task-add
perch msg scratchpad
```

The Nix launcher supplies the following defaults when called without arguments. Use the full command for a binary built in this checkout.

```sh
./target/release/perch --backend wayland --compact --daylight --no-dock --keep-system-notifications
```

A second compact launch reveals the running instance. To change startup flags, run `perch msg quit` first. If Wayland cannot connect, check `WAYLAND_DISPLAY` against the sockets in `$XDG_RUNTIME_DIR`. For a session on `wayland-0`, use `WAYLAND_DISPLAY=wayland-0 perch`.

## IPC commands

Run `perch msg --help` to check the installed version. Commands go to the running compact instance over `$XDG_RUNTIME_DIR/linux-perch.sock`. Use `perch msg status --json` for a live snapshot without opening a panel. Other messages are one-way actions. A successful send means the request reached the socket. A disabled panel ignores its commands.

| Command | What happens |
|---|---|
| `perch msg status` | Inspect the running bar. Add `--json` for a single line with the PID, loaded modules, panel, theme, tray IDs, banner state, warnings and connection cues. |
| `perch msg reveal` | Open the current panel and give it keyboard focus. |
| `perch msg modules` | Open or close the panel strip. Tab and Shift+Tab cycle through enabled panels in TOML order. |
| `perch msg search` | Focus application and calculator search. Web searches use DuckDuckGo. |
| `perch msg task-add` | Focus the task input. Use the arrow keys here to select a task for completion or time logging. |
| `perch msg scratchpad` | Open Notes and focus the current local draft. |
| `perch msg append` | Append the entire draft to the synced Markdown file and show the result in Notes. Repeated sends create repeated entries. |
| `perch msg windows` | Show running Wayland windows. Press a displayed digit or use ↑/↓ and Enter to focus a window. |
| `perch msg tray` | Browse StatusNotifierItem tray apps and their menus, including Transcrust. |
| `perch msg dismiss` | Dismiss all active Perch dropdowns and mark history read. |
| `perch msg pause-notifications` | Toggle banner visibility. The pause mark stays visible while history and expiry timers continue. Unexpired cards return on resume. |
| `perch msg notifications` | Open the notification history panel. |
| `perch msg network` | Run the Wi-Fi picker at `~/bin/fuzzelfi.sh` through Bash. |
| `perch msg wg` | Toggle NordVPN. The command retains its old name. Tailscale is unaffected. |
| `perch msg toggle` | Edit clock, Wi-Fi, Tailscale and NordVPN indicator visibility. Select with ↑/↓, change with Space, save with Enter or discard with Esc. |
| `perch msg server` | Check configured services. A digit or Enter starts or stops the selected service. The Tailscale row is read-only. |
| `perch msg power` | Open lock, suspend, reboot and shutdown actions. **A digit or Enter executes immediately.** |
| `perch msg quit` | Stop the running compact instance. |

## SartWC keys

The [keyboard fragment](packaging/sartwc-compact.xml) matches the migrated bindings. These are compositor shortcuts. Perch itself does not register global keys.

| Keys | Action |
|---|---|
| Right Alt, on release | Dismiss all Perch notifications |
| Alt+B / Alt+F | Start or reveal Perch / switch windows |
| Alt+N | Pause or resume banners |
| Alt+V / Alt+W | Toggle NordVPN / open Wi-Fi picker |
| Alt+T / Alt+S | Toggle indicators / manage servers |
| Super+Escape | Power menu |
| Super+Space / Super+A | Modules / tray |
| Super+S / Super+D | Search / DayLight tasks |
| Super+N / Super+I | Scratchpad / notification history |

Alt+Tab remains SartWC’s switcher. Print remains available for dictation.

Power and server actions use `[power]` and `[[server.processes]]` in `~/.config/linux-perch/commands.toml`. If that file is absent, Perch reads `~/.config/ferritebar/config.toml`. These files contain executable shell commands. Services use user systemd units and support explicit `unit_name` values.

## Tasks, time and notes

With `--daylight`, Perch asks `day-tui` on PATH for today’s Now and Wrapped rows. The CLI owns the vault, including any `DAYLIGHT_TASKS_DIR` override. Without that flag, Perch uses its local checklist.

1. Run `perch msg task-add`. Type `laundry #house` and press Enter. DayLight can reuse the existing `laundry.md`, merging the tag and keeping the body and earlier completions.
2. With the input empty, use ↑ or ↓ to select Laundry. Press **L**, type `25 folding` and press Enter. This logs 25 minutes on the selected task for today with the note `folding`. The task stays open and the total refreshes.
3. In log mode, `25` alone records minutes without a note. Esc cancels. **In the normal input, `25` creates a task named 25.** Enter on a selected row with an empty input completes it. Click a completed row to reopen it.

For scratch notes, run `perch msg scratchpad`. The local draft autosaves. **Ctrl+Enter** or `perch msg append` adds a separate entry to `~/syncthing/scratchpad.md` and leaves the draft intact. Clear or replace it before writing a different entry. Each save uses the local date, even for multiple entries on the same day.

```text
[12-31-2026]

Pick up laundry detergent.

[12-31-2026]

Check the dryer filter.
```

## What the bar shows

- **Memory pressure.** RAM and swap appear independently above 50% and stay visible until a poll reads 50% or lower. Battery fill follows the configured charge ceiling. The number is actual charge. With a ceiling of 80, a full icon can read 80%.
- **Connections.** The first confirmed reading is silent. Wi-Fi changes, including roaming, show wireless arcs for three seconds. Tailscale uses linked nodes for mesh access. NordVPN uses a lock that turns green on confirmed connection. The mesh icon reports local Tailscale status. It cannot confirm that a particular phone is reachable.
- **Window switching.** Each row uses the focused app icon lookup and size (20×20). The picker keeps a stable snapshot of up to eight numbered rows per page. Reopen it to refresh. It distinguishes separate windows of the same app. The [optional SartWC workspace query](packaging/sartwc-workspace-query.patch) enables workspace grouping. Without that query the list is flat.
- **Tray.** Apps such as Transcrust and qBittorrent stay beside the clock while registered. Left-click opens the app menu if available. Right-click asks the app to activate. With more than four entries the fourth slot opens the full list. When the last app leaves, the space closes.
- **Dictation.** The SNI tray can coexist with Ferritebar or host the watcher itself. Transcrust state changes appear without stealing keyboard focus. In the tray, Enter or → opens a menu, ← goes back, Space activates the app and Esc closes. Engine selection and correction are available through Transcrust’s menu.
## Notification dropdowns

Enable the `notifications` panel and set the following in the existing TOML section. Stop the previous notification daemon before enabling ownership. Perch leaves an existing owner alone and falls back to passive monitoring if the name is taken.

```toml
[notifications]
claim_daemon = true
suppress_system_popups = false
```

In compact mode Perch now serves `org.freedesktop.Notifications`. It places cards under the bar without taking keyboard focus. A positive sender timeout expires the card. A zero or unspecified timeout leaves it until dismissal. Click × or right-click a card to close one. Click an action button to send the selected action to the caller. Right Alt clears the whole stack. Super+I opens local history. Transient notifications skip persistent history.

Try `notify-send -t 0 "Perch" "Release Right Alt to dismiss"`. If no card appears, check `[popups]` has `notifications = true`, Do Not Disturb is off, and `busctl --user status org.freedesktop.Notifications` shows Perch. Cards appear when the bar is collapsed. With `claim_daemon = false`, a separate daemon such as Mako owns banners and its own dismissal queue.

## Configure what loads

Use `perch config path` to locate the file and `perch config validate` to catch typos without saving anything. Compare `perch config effective` with `perch config effective --offline` to see which startup flags and compact filters affect the live bar. A malformed edit leaves the last good config active. Avoid sharing private feed URLs from the TOML.

Edit `~/.config/linux-perch/config.toml`. Put `panels` before any section header. Merge the other keys into the existing sections. This example keeps seven panels.

```toml
panels = ["todo", "notes", "search", "clipboard", "notifications", "controls", "taskmgr"]

[general]
icon_theme = "YAMIS"
font_family = "IBM Plex Sans"
font_scale = 1.05
scratchpad_file = "scratchpad.md"

[island]
follow_theme = true
compact_clock = true
charge_ceiling = 80
show_wifi = true
show_mesh = true
show_privacy = true
```

- **Panels reload live.** Settings → Tabs also edits the list. Removing a panel unloads it and stops its polling. Reordering preserves state. An absent key uses defaults. `panels = []` leaves Settings, the compact bar, tray and independent menus available.
- Other compact panel names are `calendar`, `widgets`, `tools` and `shelf`. Compact mode skips Music, AI, Wallpapers and Screen Time. Tools retains file conversion and hides screenshots. Task Manager is separate from Screen Time.
- **Icons.** Compact mode looks in `~/.local/share/icons/YAMIS` for focused apps, switcher rows and named tray icons. It uses the desktop foreground color. Missing icons retain their previous fallback. An empty `icon_theme` disables this lookup.
- **Fonts and colors reload live.** Use an installed family and a scale between 0.8 and 1.25. Large text may clip in fixed panels. Compact mode follows `~/syncthing/theme-<hostname>.json` and retains the last valid palette on malformed updates. On Zed the file is `~/syncthing/theme-zed.json`. The `BASE16_THEME_FILE` environment variable overrides this path. Set `follow_theme = false` to use Perch’s own theme.
- **Storage.** The scratchpad filename is relative to `~/syncthing`. Its parent directory must exist.

## Release and update

The [NixOS release](https://github.com/jaycee1285/linux-perch/releases/tag/v0.1.0) stays pinned to `v0.1.0`. Run `./release.sh --package-only` to build locally. Run `./release.sh` to publish or replace the x86_64 Linux archive. The script prints the Nix hash. Push source changes separately. Replacing the asset leaves the original tag in place.

The Nix package lives in `~/repos/config/tauri.nix`, with `apps.linux-perch` selected in `home/gui-apps.nix`. Use `./release.sh --update-nix` to publish, verify and update the Nix package. Use `./release.sh --deploy` to switch the live bar as well. For development use `./dev.sh`, then `./dev.sh --installed` to return to the local pin. See the [main README](README.md) for build and packaging details.
