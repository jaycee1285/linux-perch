# Source from the repository root. Keep argv intact across nix-shell.
if [[ -z ${PERCH_SHELL:-} && -e /etc/NIXOS ]]; then
    printf -v command '%q ' "./${0##*/}" "$@"
    exec nix-shell shell.nix --run "exec $command"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-5}"
