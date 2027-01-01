"""Switch one compact Wayland session, leaving unrelated daemons alone."""

import argparse
import fcntl
import json
import os
import shutil
import subprocess as sp
import sys
import time
import tomllib
from pathlib import Path

FLAGS = [
    "--compact",
    "--backend",
    "wayland",
    "--daylight",
    "--no-dock",
    "--keep-system-notifications",
]
WATCHER = "org.kde.StatusNotifierWatcher"
NOTICES = "org.freedesktop.Notifications"
SESSION = (
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XDG_SESSION_TYPE",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "LINUX_PERCH_CONFIG_DIR",
    "LINUX_PERCH_DATA_DIR",
    "BASE16_THEME_FILE",
    "DAYLIGHT_TASKS_DIR",
    "PATH",
)


def output(*args):
    return sp.check_output(args, text=True, timeout=6).strip()


def owners():
    rows = (
        line.split()
        for line in output("busctl", "--user", "--no-pager", "list").splitlines()
    )
    return {
        row[0]: int(row[1])
        for row in rows
        if len(row) > 1 and row[0] in (WATCHER, NOTICES) and row[1].isdigit()
    }


def running(runtime):
    # The endpoint holds an exclusive flock for its lifetime, even on older builds.
    lock = runtime / "linux-perch.lock"
    if not lock.exists():
        return None
    stat = lock.stat()
    key = f"{os.major(stat.st_dev):02x}:{os.minor(stat.st_dev):02x}:{stat.st_ino}"
    for line in Path("/proc/locks").read_text().splitlines():
        fields = line.split()
        if fields[1] == "FLOCK" and fields[5] == key:
            proc = Path("/proc") / fields[4]
            if proc.stat().st_uid != os.getuid() or (
                proc / "exe"
            ).resolve().name not in (
                "perch",
                ".perch-wrapped",
                "linux-perch",
                ".linux-perch-wrapped",
            ):
                raise RuntimeError("Unrecognized owner of Perch lock")
            return proc
    return None


def session(runtime, proc):
    env = dict(os.environ)
    if proc:
        for entry in (proc / "environ").read_bytes().split(b"\0"):
            key, _, value = os.fsdecode(entry).partition("=")
            if key in SESSION:
                env[key] = value
    display = env.get("WAYLAND_DISPLAY", "")
    if not display or not (runtime / display).is_socket():
        sockets = [
            p
            for p in runtime.glob("wayland-*")
            if p.name[8:].isdigit() and p.is_socket()
        ]
        if len(sockets) != 1:
            raise RuntimeError("Set WAYLAND_DISPLAY to a live compositor socket")
        env["WAYLAND_DISPLAY"] = sockets[0].name
    env["XDG_RUNTIME_DIR"] = str(runtime)
    env.setdefault("DBUS_SESSION_BUS_ADDRESS", f"unix:path={runtime}/bus")
    return {k: env[k] for k in SESSION if k in env}


def start(binary, flags, env, unit):
    sp.run(
        [
            "systemd-run",
            "--user",
            "--collect",
            "--unit=" + unit,
            *[f"--setenv={k}={v}" for k, v in env.items()],
            str(binary),
            *flags,
        ],
        check=True,
    )


def switch(binary, dev):
    runtime = Path(os.getenv("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}"))
    if runtime.stat().st_uid != os.getuid():
        raise RuntimeError("Wrong runtime directory owner")
    guard = (runtime / "perch-switch.lock").open("a")
    fcntl.flock(guard, fcntl.LOCK_EX | fcntl.LOCK_NB)
    proc = running(runtime)
    env = session(runtime, proc)
    # Keep build-shell overrides out of the live desktop.
    os.environ.update(env)
    old = (proc / "exe").resolve(strict=True) if proc else None
    args = (
        os.fsdecode((proc / "cmdline").read_bytes()).rstrip("\0").split("\0")[1:]
        if proc
        else []
    )
    if dev:
        # Cargo replaces its output on every build. Retain a bootable previous binary.
        for slot in ("a", "b"):
            target = binary.parent.parent / "live" / slot / "perch"
            if target != old:
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(binary, target)
                binary = target
                break
    path = Path(output(binary, "config", "path"))
    if path.exists():
        sp.run([binary, "config", "validate"], check=True)
    cfg = tomllib.loads(output(binary, "config", "effective", "--offline"))
    needs_notifications = cfg["notifications"]["claim_daemon"] and any(
        name.strip().lower() == "notifications" for name in cfg["panels"]
    )
    before = owners()
    oldpid = int(proc.name) if proc else None
    required = {
        name
        for name in (WATCHER, NOTICES)
        if name not in before or before[name] == oldpid
    }
    if not needs_notifications:
        required.discard(NOTICES)
    if needs_notifications and NOTICES not in required:
        raise RuntimeError(
            "Another notification daemon owns the bus. Leaving it and Perch alone."
        )
    print("Using", env["WAYLAND_DISPLAY"], "with", binary, flush=True)
    paused = False
    if proc:
        if "status" in output(old, "msg", "--help"):
            paused = json.loads(output(binary, "msg", "status", "--json"))[
                "notifications"
            ]["paused"]
        sp.run([binary, "msg", "quit"], check=True)
        for _ in range(60):
            if not proc.exists():
                break
            time.sleep(0.1)
        else:
            raise RuntimeError(
                "Previous Perch did not exit. No second instance started."
            )
    unit = f"perch-live-{os.getpid()}"
    try:
        start(binary, FLAGS, env, unit)
        for _ in range(60):
            time.sleep(0.15)
            current = running(runtime)
            if current and current.name == output(
                "systemctl", "--user", "show", unit, "-p", "MainPID", "--value"
            ):
                pid = int(current.name)
                bus = owners()
                if all(bus.get(name) == pid for name in required):
                    status = json.loads(output(binary, "msg", "status", "--json"))
                    if (
                        status["pid"] == pid
                        and status["compact"]
                        and status["notifications"]["owner"] == needs_notifications
                    ):
                        if paused and "notifications" in status["modules"]:
                            sp.run([binary, "msg", "pause-notifications"], check=True)
                        print(
                            f"Verified PID {pid}, {unit}, bus names {sorted(required)}, tray {status['tray']}"
                        )
                        return
        raise RuntimeError(
            f"Startup verification failed. Inspect journalctl --user -u {unit}"
        )
    except (Exception, KeyboardInterrupt):
        sp.run(["systemctl", "--user", "stop", unit], check=False)
        if old and not running(runtime):
            print("Restoring", old, file=sys.stderr)
            start(old, args, env, unit + "-restore")
            for _ in range(40):
                time.sleep(0.15)
                restored = running(runtime)
                if restored and all(
                    owners().get(n) == int(restored.name)
                    for n, p in before.items()
                    if p == oldpid
                ):
                    print("Restored previous Perch", restored.name, file=sys.stderr)
                    break
            else:
                print("Rollback could not be verified", file=sys.stderr)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--dev", action="store_true")
    opts = parser.parse_args()
    switch(opts.binary.resolve(strict=True), opts.dev)
