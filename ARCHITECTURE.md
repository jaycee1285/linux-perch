# Architecture

`linux-perch` is a pure-Rust desktop overlay built with zero GTK, Qt, Electron, or WebView dependencies. The `perch` executable renders directly to Wayland (`wlr-layer-shell` + `wl_shm`) or X11 (`x11rb` + EWMH + ARGB + XShape) using `tiny-skia` and `cosmic-text`.

## Module Map

| Module | Responsibility |
|---|---|
| `src/main.rs` | CLI parsing (`clap`), Wayland -> X11 auto fallback, headless modes |
| `src/app.rs` | Central `App` state machine (`PlatformHost`), spring transitions, hover/collapse timers, event draining |
| `src/app/bar.rs` and `src/compact.rs` | Compact samples, palette, focus icon, indicator lifetimes and centered layout |
| `src/app/shortcuts.rs` and `src/menu.rs` | Action routing, panel availability, keyboard focus and picker state |
| `src/app/banners.rs` and `src/notify.rs` | D-Bus ownership, card expiry, actions, banner presentation and dismissal. The notifications panel owns persisted history |
| `src/ipc.rs` and `src/app/inspect.rs` | One-way Unix datagram shortcuts and read-only snapshots returned by the UI thread |
| `src/tray.rs` | StatusNotifierItem registration, menus and dictation cues |
| `src/config/` | TOML config (`config.toml`), 8 theme presets, XDG paths, `notify` live hot-reload |
| `src/storage.rs` | Atomic JSON persistence (`.tmp` -> rename) with `.bad` recovery |
| `src/i18n/` | English (`en`) and Turkish (`tr`) strings + system locale detection |
| `src/geometry.rs` | DPI-aware island & dock rectangles, concave shoulder arc geometry |
| `src/animation.rs` | Spring physics, wavy seek bar curve, Catmull-Rom sparkline smoothing |
| `src/ui/` | `Painter` (`tiny-skia` + `cosmic-text`), 50+ procedural vector icons, hit regions, text inputs, scrollbars |
| `src/platform/` | `wayland.rs` (`smithay-client-toolkit`), `x11.rs` (`x11rb`), `dbus.rs` (`zbus` MPRIS2/UPower), `desktop.rs` (`.desktop` scanner & launcher) |
| `src/panels/` | 15 Dynamic Island tabs (`Panel` trait) + interactive `settings.rs` |
| `src/popups.rs` | OSD popups (`Level` and `Popup` size classes) with `can_wait` queue |
| `src/dock/` | Optional Glass Dock (`GlassDock`) + Gaussian hover magnification (`Lens`) |
| `src/shots.rs` | Headless high-DPI gallery renderer (`--screenshots <DIR>`) |

## Rendering & Input Regions

1. Both Wayland and X11 allocate a surface covering the maximum `Expanded` footprint so the surface never resizes or flickers during spring animations.
2. On every frame where the active bounding box changes, `linux-perch` updates the Wayland `wl_surface.set_input_region` or X11 `shape::rectangles(..., SK::INPUT)` to cover the visible pill and any notification cards, making surrounding transparent pixels completely click-through.
3. All background work (MPRIS polling, weather, lyrics, `.ics` sync, clipboard polling, `/proc` sampling) runs off the UI loop and communicates via `EventSender` (`mpsc` + `calloop::ping`).

## Inspection and reload

The compact instance owns a lock and a mode 0600 socket under `XDG_RUNTIME_DIR`. A second launch sends reveal. The CLI binds an ephemeral Linux abstract return address only for queries. The listener passes a response channel to the UI thread, which snapshots loaded panels and current state before replying. A timeout bounds the wait for a stalled or older instance. A status request does not activate a panel, change unread state, or query external commands.

The file watcher handles atomic saves. Module changes update the panel set and associated workers. Invalid TOML keeps the last good runtime configuration. `config validate` adds diagnostics to ordinary parsing without changing startup compatibility. Palette changes come from base16changer’s machine-specific JSON file.

## Verification

[CONTRIBUTING.md](CONTRIBUTING.md) describes the local checks. The Rust suite covers panel rendering, configuration, storage and interaction. Private Wayland tests exercise real key events, input regions, IPC, tray handoff, notification actions and reloads. The X11 backend remains available for separate smoke tests.
