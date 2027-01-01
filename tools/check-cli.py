"""CLI checks run without a display, a running bar or access to real configuration."""

import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    cfg = root / "nested/config.toml"
    env = dict(
        os.environ,
        HOME=directory,
        XDG_RUNTIME_DIR=directory,
        LINUX_PERCH_CONFIG_DIR=str(cfg.parent),
    )

    def run(*args, ok=True):
        result = subprocess.run(
            [binary, *args],
            env=env,
            check=False,
            capture_output=True,
            text=True,
            timeout=4,
        )
        assert (result.returncode == 0) == ok, (args, result.stderr)
        return result.stdout if ok else result.stderr

    assert run("config", "path").strip() == str(cfg)
    defaults = tomllib.loads(run("--print-default-config"))
    assert tomllib.loads(run("config", "effective")) == defaults
    run("config", "validate", ok=False)
    run("msg", "status", "--json", ok=False)
    assert not cfg.parent.exists()
    cfg.parent.mkdir()
    for text in [
        "panels = [",
        'panels=["unknown"]',
        'panels=["Todo","todo"]',
        "[general]\nfont_scale=3.0",
        "[island]\ncharge_ceiling=0",
        "[general]\nfont_sacle=1.1",
        '[theme]\npreset="mystery"',
    ]:
        cfg.write_text(text)
        run("config", "validate", ok=False)
        assert cfg.read_text() == text
    cfg.write_text('panels=[]\n[general]\nicon_theme="YAMIS"\n[theme]\ntint="#123456"')
    run("config", "validate")
    effective = tomllib.loads(run("config", "effective", "--offline"))
    assert effective["panels"] == [] and effective["general"]["icon_theme"] == "YAMIS"
    assert effective["island"] == defaults["island"]
    print("Passed: read-only config commands, validation, defaults and offline IPC")
