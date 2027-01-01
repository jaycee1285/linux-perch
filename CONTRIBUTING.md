# Developing Perch

## Local loop

Run `./dev.sh --build-only` to compile without touching the display. NixOS scripts enter `shell.nix` automatically. Use `nix-shell` for an interactive Rust, Clippy, rustfmt, pkg-config and Wayland environment. The first build populates a separate Cargo cache under `target/quick`. Dependencies use optimization level 1. Perch itself uses incremental compilation, debug assertions and line tables. Release optimization is unchanged.

Run `./check.sh` before a live switch. It checks formatting, Clippy with warnings denied, unit and integration tests, CLI behavior and two isolated desktop scenarios. The private tests use temporary homes, D-Bus sessions, keyboard seats, fake network and power commands and a temporary task vault. Set `PERCH_SMOKE_DIR` to keep the resulting PNG files.

- `./check.sh --rust` runs Rust and CLI checks without a compositor or Transcrust checkout.
- `./check.sh --desktop` builds the quick binary and runs CLI and private desktop checks.
- The desktop checks prefer the running SartWC executable and fall back to labwc in the shell. Set `PERCH_LABWC` to the absolute path of a particular labwc binary. Set `PERCH_WORKSPACE_QUERY=1` only when testing a build with the [workspace query patch](packaging/sartwc-workspace-query.patch).
- The tray fixture compiles the real Transcrust tray modules against synthetic state. Set `TRANSCRUST_SRC` to its src directory or `PERCH_TRAY_FIXTURE` to a prebuilt fixture. The default is `~/repos/transcrust/src`. Ferritebar handoff and DayLight checks run when those programs are on PATH.
- Set `CARGO_NET_OFFLINE=true` when dependencies are already cached. The release script builds offline.

## Live session

`./dev.sh` checks the config and discovers the running instance through the socket lock in the user runtime directory. It inherits that process’s Wayland display and session bus. With no running bar it needs a usable display or one unambiguous Wayland socket. It launches through the systemd user manager, checks the PID, IPC and applicable D-Bus names, and attempts to restore the previous process if startup verification fails. A different notification owner blocks a requested takeover.

A restart closes open panels and discards transient banners. Local history persists. `./dev.sh --installed` starts the local Nix release again. Set `PERCH_INSTALLED` if it is elsewhere. Use `perch msg status --json` to inspect the result and `journalctl --user -u UNIT` for the unit printed by the switch.

## Publication

Source pushes and releases are independent. The GitHub workflows are disabled. The [release modes](README.md#build-and-test-on-nixos) retain the same version and URL. Publishing requires GitHub CLI access to jaycee1285/linux-perch. The Nix modes use `~/repos/config/tauri.nix` or `PERCH_NIX_FILE`, with its adjacent lib directory. They build a scratch copy, test both executable names, check for concurrent edits and replace only the Perch hash. Backups go under `~/.local/state/perch-releases`.

Deployment updates `~/.local/state/linux-perch-release` and keeps the previous Nix store path rooted at `~/.local/state/linux-perch-previous`. It does not commit the config repo or switch the entire OS. If a Home Manager profile takes precedence over the local launcher, it will pick up the pin on its next activation. Publishing may already have replaced the remote asset if a later build or live check fails.
