"""Verify a staged Perch pin, then update just its hash in tauri.nix."""

import argparse
import base64
import hashlib
import os
import re
import shutil
import subprocess as sp
import tempfile
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
STATE = Path.home() / ".local/state"
EXPR = '(import (builtins.toPath (builtins.getEnv "PERCH_NIX_FILE")) { pkgs = import <nixpkgs> {}; openswarm-src = null; }).linux-perch'


def pinned(text, digest, version):
    match = re.search(
        r"(?ms)^  linux-perch = pkgs\.stdenv\.mkDerivation rec \{.*?^  \};", text
    )
    if not match:
        raise ValueError("Missing linux-perch derivation")
    block = match.group()
    if (
        f'version = "{version}";' not in block
        or "jaycee1285/linux-perch/releases/download/" not in block
    ):
        raise ValueError("Unexpected Perch version or release URL")
    updated, count = re.subn(r'hash = "sha256-[^"]+";', f'hash = "{digest}";', block)
    if count != 1:
        raise ValueError("Expected exactly one Perch hash")
    return text[: match.start()] + updated + text[match.end() :]


def build(config, content, directory, version):
    staged = directory / "tauri.nix"
    staged.write_text(content)
    (directory / "lib").symlink_to(config.parent / "lib")
    link = directory / "result"
    sp.run(
        ["nix-build", "--expr", EXPR, "--out-link", link],
        env=dict(os.environ, PERCH_NIX_FILE=str(staged)),
        check=True,
    )
    package = link.resolve(strict=True)
    for name in ("perch", "linux-perch"):
        if (
            sp.check_output([package / "bin" / name, "--version"], text=True).strip()
            != f"perch {version}"
        ):
            raise ValueError(f"Bad {name} launcher")
    return package


def activate(package):
    root = STATE / "linux-perch-release"
    previous = root.resolve(strict=True) if root.is_symlink() else None

    def pin(path, output):
        sp.run(["nix-store", "--add-root", path, "--realise", output], check=True)

    if previous and previous != package:
        pin(STATE / "linux-perch-previous", previous)
    pin(root, package)
    try:
        sp.run(["python3", HERE / "live.py", package / "bin/perch"], check=True)
    except (Exception, KeyboardInterrupt):
        if previous:
            pin(root, previous)
        raise
    profile = Path.home() / ".local/bin/perch"
    if (
        profile.exists()
        and Path("/etc/profiles/per-user", Path.home().name, "bin/perch").exists()
    ):
        print(
            "The active Home Manager profile may still select a previous build until the next switch."
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("version")
    parser.add_argument("--deploy", action="store_true")
    args = parser.parse_args()
    cfg = Path(
        os.getenv("PERCH_NIX_FILE", Path.home() / "repos/config/tauri.nix")
    ).resolve(strict=True)
    digest = (
        "sha256-"
        + base64.b64encode(hashlib.sha256(args.archive.read_bytes()).digest()).decode()
    )
    before = cfg.read_text()
    after = pinned(before, digest, args.version)
    with tempfile.TemporaryDirectory(prefix="perch-nix-") as temp:
        package = build(cfg, after, Path(temp), args.version)
        if before != after:
            backup = (
                STATE / "perch-releases" / datetime.now().strftime("%Y%m%d-%H%M%S-%f")
            )
            backup.mkdir(parents=True, mode=0o700)
            shutil.copy2(cfg, backup / "tauri.nix")
            print("Previous config saved at", backup / "tauri.nix", flush=True)
            with tempfile.TemporaryDirectory(dir=cfg.parent) as staging:
                candidate = Path(staging) / cfg.name
                candidate.write_text(after)
                shutil.copymode(cfg, candidate)
                if cfg.read_text() != before:
                    raise RuntimeError(
                        "tauri.nix changed during the build. Kept the newer file."
                    )
                candidate.replace(cfg)
        print("Verified", cfg, digest, flush=True)
        if args.deploy:
            activate(package)


if __name__ == "__main__":
    main()
