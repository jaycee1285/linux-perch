# Perch on Zed

Read JOHN-README.md for user behavior and ARCHITECTURE.md for ownership. The executable is `perch`. Keep the existing linux-perch config, data, desktop ID, socket and release URL.

- Build with `./dev.sh --build-only`. Run `./check.sh` for private Rust, CLI, Wayland and D-Bus checks. See CONTRIBUTING.md for the fixture and optional checks. Use `nix-shell` for individual Cargo commands.
- Inspect with `perch msg status --json`, `perch config path` and `perch config validate`. Compare `perch config effective` with `perch config effective --offline`. Keep private TOML, task text and real desktop captures out of logs and commits.
- Compact behavior lives in src/app/bar.rs. Shortcuts and notification presentation live in src/app/shortcuts.rs and banners.rs. Keep rendering in src/compact.rs, notification transport in src/notify.rs and read-only replies in src/app/inspect.rs.
- SartWC owns global keys and window placement. Mirror binding changes in packaging/sartwc-compact.xml and the user guide. DayLight owns task writes via day-tui. The desktop palette is ~/syncthing/theme-zed.json. The phone uses a separate file.
- For a requested live smoke use `./dev.sh` and verify ownership and focus. `./dev.sh --installed` restores the pinned build. Leave other tray clients, networking and dictation running. Use private fixtures for power, VPN and service changes.
- `./release.sh --package-only` stays local. Plain release.sh publishes. `--update-nix` also builds and updates the config pin. `--deploy` switches the live session too. Keep v0.1.0 and the disabled GitHub workflows. Preserve unrelated config edits.
