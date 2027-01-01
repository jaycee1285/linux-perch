#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
case "${1:-}" in
    --installed)
        exec python3 tools/live.py "${PERCH_INSTALLED:-$HOME/.local/state/linux-perch-release/bin/perch}" ;;
    ""|--build-only) ;;
    *) echo "Usage: ./dev.sh [--build-only|--installed]" >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || exit 2
source tools/env.sh
cargo build --locked --profile quick --bin perch
binary="$CARGO_TARGET_DIR/quick/perch"
"$binary" --version
if [[ ${1:-} != --build-only ]]; then
    exec python3 tools/live.py "$binary" --dev
fi
