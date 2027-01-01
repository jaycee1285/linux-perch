#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"
if [[ $# -gt 1 || ( $# -eq 1 && $1 != --package-only ) ]]; then
  echo "Usage: ./release.sh [--package-only]" >&2
  exit 2
fi

APP=perch
REPO=jaycee1285/linux-perch
# Keep the URL in tauri.nix stable. Only the hash changes between builds.
VERSION=0.1.0
TAG="v$VERSION"
ASSET="linux-perch-$TAG-linux-x86_64.tar.xz"
URL="https://github.com/$REPO/releases/download/$TAG/$ASSET"

if [[ $(uname -sm) != "Linux x86_64" ]]; then
  echo "This release targets x86_64 Linux." >&2
  exit 1
fi

if [[ -z ${PERCH_RELEASE_SHELL:-} && -e /etc/NIXOS ]]; then
  export PERCH_RELEASE_SHELL=1
  export PERCH_PACKAGE_ONLY="${1:-}"
  exec nix-shell -p pkg-config libxkbcommon wayland patchelf --run 'exec ./release.sh ${PERCH_PACKAGE_ONLY:+"$PERCH_PACKAGE_ONLY"}'
fi

if [[ $# == 0 ]]; then
  empty=$(gh repo view "$REPO" --json isEmpty --jq .isEmpty)
  if [[ $empty != false ]]; then
    echo "Push a first commit to $REPO before publishing. Use --package-only for a local build." >&2
    exit 1
  fi
fi

echo "==> Building $APP $TAG"
cargo build --release --locked --offline --bin "$APP"
binary="${CARGO_TARGET_DIR:-target}/release/$APP"
if [[ $("$binary" --version) != "$APP $VERSION" ]]; then
  echo "Expected $APP $VERSION. Check Cargo.toml against the pinned release." >&2
  exit 1
fi

umask 022
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
install -Dm755 "$binary" "$stage/bin/$APP"
ln -s "$APP" "$stage/bin/linux-perch"
# Patch the staged copy only. autoPatchelfHook restores the Nix loader at install.
patchelf --remove-rpath "$stage/bin/$APP"
patchelf --set-interpreter /lib64/ld-linux-x86-64.so.2 "$stage/bin/$APP"
install -Dm644 packaging/linux-perch.desktop "$stage/share/applications/linux-perch.desktop"
install -Dm644 -t "$stage/share/doc/linux-perch" LICENSE NOTICE.md README.md packaging/sartwc-compact.xml
"$binary" --print-default-config > "$stage/share/doc/linux-perch/config.example.toml"

mkdir -p dist
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
  -cJf "dist/$ASSET" -C "$stage" bin share
sha=$(sha256sum "dist/$ASSET" | cut -d ' ' -f1)
hash="sha256-$(printf '%s' "${sha^^}" | basenc --base16 -d | base64)"
echo "==> $PWD/dist/$ASSET"
echo "SHA256: $sha"
printf '  version = "%s";\n  url = "%s";\n  hash = "%s";\n' "$VERSION" "$URL" "$hash"

if [[ $# == 0 ]]; then
  if gh release view "$TAG" --repo "$REPO" >/dev/null 2>&1; then
    gh release upload "$TAG" "dist/$ASSET" --clobber --repo "$REPO"
  else
    gh release create "$TAG" "dist/$ASSET" --repo "$REPO" --title "$TAG" \
      --notes "Personal binary release for NixOS install."
  fi
fi
