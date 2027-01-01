#!/usr/bin/env bash
# Run with pkg-config and dbus development files available.
set -eu
source_dir=${TRANSCRUST_SRC:-$HOME/repos/transcrust/src}
if [[ ! -f "$source_dir/tray.rs" ]]; then
    echo "Set TRANSCRUST_SRC to the Transcrust src directory or PERCH_TRAY_FIXTURE to a built fixture" >&2
    exit 1
fi
work=$(mktemp -d)
trap 'rm -f "$work"/{state,tray,trayicon,main}.rs "$work"/Cargo.{toml,lock}; rmdir "$work"' EXIT
for module in state tray trayicon; do
    ln -s "$source_dir/$module.rs" "$work/$module.rs"
done
cp "$(dirname "$0")/tray-fixture.rs" "$work/main.rs"
cat >"$work/Cargo.toml" <<'TOML'
[package]
name = "perch-tray-fixture"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "perch-tray-fixture"
path = "main.rs"
[dependencies]
ksni = "0.2"
tokio = { version = "1", features = ["macros", "rt", "sync"] }
TOML
cargo build --manifest-path "$work/Cargo.toml" --target-dir "${CARGO_TARGET_DIR:-$PWD/target}/tray-fixture"
