# Perch

A keyboard-driven Wayland bar for SartWC. The focused app, battery and clock stay centered. RAM and swap warnings appear independently above 50% and stay until usage falls back to 50% or below. Wi-Fi, NordVPN and Tailscale have separate indicators. A tray app keeps its slot until it exits.

![Two notification cards below the compact bar](docs/screenshots/notifications.png)

[Keyboard shortcuts and configuration](JOHN-README.md) · [Development](CONTRIBUTING.md) · [Architecture](ARCHITECTURE.md) · [Türkçe](README.tr.md)

## Run it

On Zed the Nix wrapper starts the compact Wayland bar with DayLight enabled and the dock off. A second launch reveals the existing instance.

```sh
perch
perch msg windows
perch msg status --json
```

Alt+F opens the window switcher. Select a number or use the arrows and Enter. Super+Space opens the module strip. Tab and Shift+Tab move between enabled panels. Escape returns focus to your app.

![Two windows in the numbered switcher](docs/screenshots/switcher.png)

Alt+N pauses and resumes banners. Right Alt dismisses them. Super+I opens history. Perch needs the notifications panel and `[notifications].claim_daemon = true` to own banners. An existing notification daemon retains ownership until it exits. See the [notification guide](JOHN-README.md#notification-dropdowns) before changing your session.

## Inspect the bar

| Command | What it reads |
|---|---|
| `perch config path` | Resolved config filename |
| `perch config validate` | On-disk TOML, panel names, duplicate panels, unknown fields, font scale, charging limit and theme preset |
| `perch config effective` | Live settings including startup overrides and loaded panels. Falls back to file settings and defaults when the bar is absent |
| `perch config effective --offline` | File settings and defaults, even during a live session |
| `perch msg status --json` | Process, backend, focus, panels, menu, palette, notification state, tray IDs, battery, warnings and temporary indicators |

These commands leave the file and keyboard focus alone. `perch config validate` exits nonzero for a missing file. The default path is `~/.config/linux-perch/config.toml`. Review effective TOML before sharing it because it can include private feed URLs. See [privacy](PRIVACY.md).

## Build and test on NixOS

```sh
./dev.sh --build-only
./check.sh
```

The scripts enter [shell.nix](shell.nix) automatically. The full private desktop test uses the Transcrust sources in `~/repos/transcrust/src`. Run `./check.sh --rust` for a standalone checkout. The [development guide](CONTRIBUTING.md) covers dependencies, overrides and the live switch.

| Command | Effect |
|---|---|
| `./dev.sh` | Build the incremental profile and replace the current session’s Perch after checking its config |
| `./dev.sh --installed` | Return to the locally pinned Nix build |
| `./release.sh --package-only` | Assemble the Linux x86_64 archive locally |
| `./release.sh` | Publish that build to the pinned GitHub release |
| `./release.sh --update-nix` | Publish, verify GitHub’s hash, build the Nix package and update its pin |
| `./release.sh --deploy` | Also switch the user’s local release link and restart the running bar |

The pinned [v0.1.0 release](https://github.com/jaycee1285/linux-perch/releases/tag/v0.1.0) uses `linux-perch-v0.1.0-linux-x86_64.tar.xz`. The Nix recipe patches its loader. Run `target/quick/perch` or `target/release/perch` for local testing. The installed `linux-perch` compatibility link accepts the same commands.

For a direct Cargo build on other distributions, install Rust with Edition 2024 support, pkg-config, Wayland and libxkbcommon development files. Run `cargo build --release --locked` and launch with the flags in [John’s guide](JOHN-README.md#start-here). The optional dock, X11 backend and full panel set remain available. Use `perch --help` to see the launch flags.

## Credits

This fork builds on [umutderler66/linux-perch](https://github.com/umutderler66/linux-perch). It retains the Rust renderer, Wayland and X11 backends, and optional Glass Dock. See the [MIT license](LICENSE) and [original credits](NOTICE.md). The screenshots use synthetic data from the private desktop tests.
