#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
source tools/env.sh
case "${1:-}" in
  "") mode=all ;;
  --rust|--desktop) mode=$1 ;;
  *) echo 'Usage: ./check.sh [--rust|--desktop]' >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || exit 2
if [[ $mode != --desktop ]]; then
    echo 'Checking formatting, lints and Rust tests'
    cargo fmt --check
    cargo clippy --locked --profile quick --all-targets -- -D warnings
    cargo test --locked --profile quick --quiet
fi
binary="$CARGO_TARGET_DIR/quick/perch"
cargo build --locked --profile quick --bin perch
python3 tools/check-cli.py "$binary"
[[ $mode != --rust ]] || exit 0
# Prefer the session's SartWC build for its bindings. Only start a private compositor.
if [[ -z ${PERCH_LABWC:-} ]]; then
    for pid in $(pgrep -u "$UID" -x labwc || true); do
        exe=$(readlink "/proc/$pid/exe" || true)
        if [[ $exe = *sartwc*/bin/labwc && -x $exe ]]; then PERCH_LABWC=$exe; break; fi
    done
fi
if [[ -n ${PERCH_LABWC:-} ]]; then
    [[ -x $PERCH_LABWC && ${PERCH_LABWC##*/} == labwc ]] || { echo 'PERCH_LABWC must point to a labwc executable' >&2; exit 1; }
    export PATH="$(dirname "$PERCH_LABWC"):$PATH"
fi
for tool in dbus-daemon gdbus notify-send grim wtype wlrctl labwc lswt alacritty; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
echo "Private desktop checks with $(command -v labwc)"
if [[ -z ${PERCH_TRAY_FIXTURE:-} ]]; then
    bash tools/build-tray-fixture.sh
    export PERCH_TRAY_FIXTURE="$CARGO_TARGET_DIR/tray-fixture/debug/perch-tray-fixture"
fi
[[ -x $PERCH_TRAY_FIXTURE ]] || { echo "Missing fixture $PERCH_TRAY_FIXTURE" >&2; exit 1; }
if command -v ferritebar >/dev/null; then export PERCH_WITH_FERRITEBAR=1; else echo 'Skipping optional Ferritebar handoff (not installed)'; fi
command -v day-tui >/dev/null || echo 'Skipping optional DayLight test (day-tui missing)'
if [[ -n ${PERCH_SMOKE_DIR:-} ]]; then mkdir -p "$PERCH_SMOKE_DIR"; fi
python3 tools/check-notifications.py "$binary"
python3 tools/check-compact.py "$binary"
