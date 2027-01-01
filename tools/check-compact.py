#!/usr/bin/env python3
"""Exercise compact shortcuts on a private headless labwc with fake services."""
from datetime import date
import json
import os
import re
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tomllib
from tempfile import TemporaryDirectory
from time import monotonic, sleep

binary = Path(sys.argv[1] if len(sys.argv)>1 else "target/release/perch").resolve()
keyboard = shutil.which("wtype")
assert keyboard and shutil.which("labwc"), "Set PATH to include wtype and labwc"


def check(root):
    cmds = root/"bin"
    cmds.mkdir()
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               XDG_CONFIG_HOME=str(root/".config"), XDG_DATA_HOME=str(root/"data"),
               XDG_STATE_HOME=str(root/"state"), XDG_CACHE_HOME=str(root/"cache"),
               GIO_USE_VFS="local",GTK_USE_PORTAL="0",
               WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1",
               DBUS_SESSION_BUS_ADDRESS="unix:path="+str(root/"no-bus"),
               DBUS_SYSTEM_BUS_ADDRESS="unix:path="+str(root/"no-bus"),
               PATH=str(cmds)+":"+os.environ["PATH"], RUST_LOG="linux_perch=debug")
    for key in ["WAYLAND_DISPLAY","WAYLAND_SOCKET","DISPLAY","LINUX_PERCH_CONFIG_DIR"]:
        env.pop(key,None)
    env["LINUX_PERCH_DATA_DIR"]=str(root/"history")
    apps=root/"data/applications"
    apps.mkdir(parents=True)
    icon=root/"switcher.svg"
    icon.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="#18b288"/><circle cx="10" cy="10" r="5" fill="white"/></svg>')
    (apps/"perchfixture.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Perch Fixture\nExec=alacritty\nIcon={icon}\nStartupWMClass=perchfixture\n")
    theme_icon=root/"data/icons/YAMIS/apps/scalable/perchfixture.svg"
    theme_icon.parent.mkdir(parents=True)
    theme_icon.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="8"/></svg>')
    history=root/"history/notifications.json"
    history.parent.mkdir()
    item=dict(app="Fixture",title="Message",body="Keep this",timestamp=1,unread=True)
    history.write_text(json.dumps([item]))
    (root/"labwc").mkdir()
    (root/"labwc/autostart").touch()
    (cmds/"perch").symlink_to(binary)
    bindings=(Path(__file__).resolve().parents[1]/"packaging/sartwc-compact.xml").read_text()
    grouped=bool(os.environ.get("PERCH_WORKSPACE_QUERY"))
    if grouped:
        bindings=bindings.replace("</keyboard>",'<keybind key="W-Tab"><action name="GoToDesktop" to="right"/></keybind></keyboard>')
    (root/"labwc/rc.xml").write_text(f'<labwc_config><desktops number="2"/>{bindings}</labwc_config>')
    for name, body in {
        "xdg-open":'echo "$1" > "$HOME/opened-url"',
        "nordvpn":'''case "$1" in
        status) echo "Status: $(cat "$HOME/status")";;
        connect) echo connect >> "$HOME/actions"; sleep .3; echo Connected > "$HOME/status";;
        disconnect) echo disconnect >> "$HOME/actions"; echo Disconnected > "$HOME/status";;
        *) exit 1;; esac''',
        "tailscale":'''echo "$*" >> "$HOME/mesh"; echo '{"BackendState":"Running","Self":{"Online":true}}' ''',
        "nmcli":'''case "$*" in *IN-USE*) cat "$HOME/wifi";; *) exit 1;; esac''',
        "systemctl":'''echo "$*" >> "$HOME/system"; exit 3''',
        "systemd-run":'''echo "$*" >> "$HOME/started"''',
        "fuzzelfi.sh":'''echo picker >> "$HOME/actions"''',
    }.items():
        path=cmds/name
        path.write_text("#!/usr/bin/env bash\n"+body+"\n")
        path.chmod(0o600 if name.endswith(".sh") else 0o700)
    themes=root/"syncthing/themes"
    themes.mkdir(parents=True)
    env.pop("BASE16_THEME_FILE", None)
    host=re.sub("[^a-z0-9_-]", "-", os.uname().nodename.lower()) or "desktop"
    desktop=root/"syncthing"/f"theme-{host}.json"
    def theme(background, target=desktop):
        palette={"background":background,"foreground":"#444444","base0b":"#69c264",
                 "base09":"#ee982d","base08":"#d84450","base0d":"#3755db"}
        (themes/"swap").write_text(json.dumps({"colors":palette}))
        (themes/"swap").replace(target)
    theme("#fafafb")
    (root/"status").write_text("Disconnected")
    (root/"wifi").write_text("*:home")
    cfg=root/".config/linux-perch"
    cfg.mkdir(parents=True)
    (cfg/"config.toml").write_text('[general]\nicon_theme = "YAMIS"\n[island]\ncompact_clock = true\n')
    (root/"syncthing/scratchpad.md").write_text("original\n")
    (cfg/"commands.toml").write_text(f'''[power]
lock_cmd = "echo lock >> {root}/actions"
suspend_cmd = "false"
reboot_cmd = "false"
shutdown_cmd = "false"
[[server.processes]]
nickname = "Test Service"
launch_command = "true"
[[server.processes]]
nickname = "tailscale"
launch_command = "false"
''')
    def content(path):
        return (root/path).read_text() if (root/path).exists() else ""
    def wait_for(predicate,what,seconds=5):
        end=monotonic()+seconds
        while not predicate():
            if monotonic()>=end:
                raise RuntimeError(what+"\n"+" ".join(l for l in content("daylog").splitlines() if "linux_perch" in l)[-600:]+content("client")[-450:]+content("fixture")[-500:]+content("fb")[-300:]+"\n"+"\n".join(l for l in content("log").splitlines() if "linux_perch" in l or "panicked" in l)[-1200:]+"\n"+content("compositor")[-500:])
            sleep(.05)
    def run(*args):
        sp.run(args,check=True,env={k:v for k,v in env.items() if k!="WAYLAND_DEBUG"},timeout=5)
    def status():
        return json.loads(sp.check_output([binary,"msg","status","--json"],env=env,timeout=4))
    def msg(action):
        run(binary,"msg",action)
    def keybind(key,mod="alt"):
        run(keyboard,"-s","100","-M",mod,"-k",key,"-m",mod)
    def released(count):
        # Count keyboard leaves, not requests. A request alone does not prove focus returned.
        wait_for(lambda:sum("wl_keyboard@" in line and ".leave," in line
                            for line in content("log").splitlines()) >= count,"focus release")
    compositor=sp.Popen(["labwc","-C",root/"labwc"],env=env,stdout=(root/"compositor").open("w"),stderr=sp.STDOUT)
    app=seat=fixture=bus=bar=None
    clients=[]
    try:
        wait_for(lambda:(root/"wayland-0").is_socket(),"headless Wayland socket")
        env["WAYLAND_DISPLAY"]="wayland-0"
        fixture_bin=os.environ.get("PERCH_TRAY_FIXTURE")
        if fixture_bin:
            # No desktop service activation. A standard session bus can launch
            # portals and gvfs mounts under the disposable runtime directory.
            conf=root/"bus.conf"
            conf.write_text(f"""<busconfig><type>session</type>
                <listen>unix:path={root}/private-bus</listen>
                <auth>EXTERNAL</auth><policy context="default">
                <allow user="{os.getuid()}"/><allow own="*"/>
                <allow send_destination="*" eavesdrop="true"/>
                <allow receive_sender="*" eavesdrop="true"/>
                </policy></busconfig>""")
            bus=sp.Popen(["dbus-daemon","--config-file="+str(conf),"--nofork","--print-address=1"],env=env,stdout=sp.PIPE,text=True)
            env["DBUS_SESSION_BUS_ADDRESS"]=bus.stdout.readline().strip()
            assert env["DBUS_SESSION_BUS_ADDRESS"].startswith("unix:")
            def owner():
                result=sp.run(["busctl","--user","--no-pager","--no-legend","list"],env=env,capture_output=True,text=True)
                return next((line.split()[1] for line in result.stdout.splitlines()
                             if line.startswith("org.kde.StatusNotifierWatcher ")),None)
            if os.environ.get("PERCH_WITH_FERRITEBAR"):
                fb=root/".config/ferritebar"
                fb.mkdir()
                (fb/"config.toml").write_text('[[modules.right]]\ntype = "tray"\n')
                bar=sp.Popen(["ferritebar"],env=env,stdout=(root/"fb").open("w"),stderr=sp.STDOUT)
                wait_for(lambda:owner()==str(bar.pid),"Ferritebar watcher")
            fixture=sp.Popen([fixture_bin],env=env,stdin=sp.PIPE,text=True,stdout=(root/"fixture").open("w"),stderr=sp.STDOUT)
        env["WAYLAND_DEBUG"]="client"
        # Keep the virtual keyboard capability present before Perch binds the seat.
        seat=sp.Popen([keyboard,"-s","110000"],env=env,stderr=sp.DEVNULL)
        sleep(.2)
        app=sp.Popen([binary,"--backend","wayland","--compact","--no-dock","--keep-system-notifications","--smoke-exit-ms","100000"],env=env,stdout=(root/"log").open("w"),stderr=sp.STDOUT)
        wait_for(lambda:"Compact readings" in content("log") and content("mesh"),"startup")
        assert "compact theme #fafafb" in content("log").lower()
        assert "Wi-Fi cue" not in content("log")
        snapshot=status()
        assert snapshot["pid"]==app.pid and snapshot["compact"] and not snapshot["dock"]
        assert snapshot["theme"]["watching"] and snapshot["theme"]["icons"]=="YAMIS"
        assert "music" not in snapshot["modules"] and "todo" in snapshot["modules"]
        effective=tomllib.loads(sp.check_output([binary,"config","effective"],env=env,timeout=4,text=True))
        assert effective["island"]["compact"] and effective["panels"]==snapshot["modules"]
        assert not effective["dock"]["enabled"] and effective["general"]["backend"]=="wayland"
        if fixture:
            wait_for(lambda:"Tray added transcrust" in content("log"),"SNI startup")
            sleep(3)
            memory={line.split()[0]:int(line.split()[1]) for line in
                    Path(f"/proc/{app.pid}/smaps_rollup").read_text().splitlines()
                    if line.startswith(("Rss:", "Pss:", "SwapPss:"))}
            print("Compact Perch with tray, before interaction (KiB)", memory,flush=True)
        msg("dismiss")
        wait_for(lambda:json.loads(history.read_text())==[dict(item,unread=False)],"dismiss keeps history")
        theme("#beef01", themes/"active.json")
        sleep(.3)
        assert "compact theme #beef01" not in content("log").lower()
        theme("#111133")
        wait_for(lambda:"Compact theme #111133" in content("log"),"theme reload")
        assert status()["theme"]["background"].lower()=="#111133"
        (root/"wifi").write_text("*:roaming")
        wait_for(lambda:"Wi-Fi cue Some(true)" in content("log"),"roaming")
        (root/"wifi").write_text("")
        wait_for(lambda:"Wi-Fi cue Some(false)" in content("log"),"disconnect")
        keybind("b")
        wait_for(lambda:"Shortcut Reveal" in content("log"),"second launch")
        run(keyboard,"-s","300","-k","Tab")
        wait_for(lambda:"Module Calendar" in content("log"),"Tab to Calendar")
        run(keyboard,"-M","shift","-k","Tab","-m","shift")
        wait_for(lambda:"Module Search" in content("log"),"Shift+Tab to Search")
        run(keyboard,"-k","Escape")
        released(1)
        keybind("w")
        wait_for(lambda:"picker" in content("actions"),"picker")
        keybind("v")
        wait_for(lambda:"Shortcut Wg" in content("log"),"VPN binding")
        msg("wg")
        wait_for(lambda:"confirmed connected=true" in content("log"),"Nord connect")
        assert content("actions").splitlines()==["picker","connect"]
        sleep(1)
        msg("wg")
        wait_for(lambda:"confirmed connected=false" in content("log"),"Nord disconnect")
        assert content("actions").splitlines()==["picker","connect","disconnect"]
        sleep(1)
        (root/"status").write_text("Connecting")
        msg("wg")
        wait_for(lambda:"VPN unknown" in content("log"),"unconfirmed status")
        assert content("actions").splitlines()==["picker","connect","disconnect"]
        keybind("t")
        sleep(.6)
        run(keyboard,"-s","200","-k","space","-k","Escape")
        released(2)
        assert "compact_clock = true" in (cfg/"config.toml").read_text()
        keybind("t")
        sleep(.6)
        run(keyboard,"-s","200","-k","space","-k","Return")
        wait_for(lambda:"compact_clock = false" in (cfg/"config.toml").read_text(),"visibility save")
        released(3)
        keybind("Escape","logo")
        sleep(.6)
        run(keyboard,"-s","200","1")
        wait_for(lambda:"lock" in content("actions"),"power dispatch")
        released(4)
        keybind("s")
        wait_for(lambda:"serverbar-test-service.service" in content("system"),"server check")
        sleep(.5)
        run(keyboard,"-s","200","2")
        sleep(.2)
        assert not content("started")
        run(keyboard,"-s","200","1")
        wait_for(lambda:"serverbar-test-service" in content("started"),"server action")
        run(keyboard,"-s","200","-k","Escape")
        assert all(line=="status --json --peers=false" for line in content("mesh").splitlines())
        released(5)
        if fixture:
            wait_for(lambda:"Tray added transcrust" in content("log"),"Transcrust registered")
            assert owner()==str((bar or app).pid)
            for state,phase in [("record","Recording"),("process","Processing"),("correct","Correcting"),
                                ("inject","Injecting"),("complete","Complete"),("error","Error"),("idle",None)]:
                print(state,file=fixture.stdin,flush=True)
                cue="Some("+phase+")" if phase else "None"
                wait_for(lambda:"Transcrust cue "+cue in content("log"),state)
            msg("tray")
            run(keyboard,"-s","500","1","-s","250","1","-s","250","2")
            wait_for(lambda:"engine 1" in content("fixture"),"nested engine radio")
            released(6)
            msg("tray")
            run(keyboard,"-s","400","1","-s","250","2")
            wait_for(lambda:"correct" in content("fixture"),"correct last dictation")
            released(7)
            assert owner()==str((bar or app).pid)
            if bar:
                bar.terminate()
                bar.wait(timeout=5)
                wait_for(lambda:owner()==str(app.pid),"Perch taking over the watcher")
                before=content("log").count("Transcrust cue Some(Recording)")
                print("record",file=fixture.stdin,flush=True)
                wait_for(lambda:content("log").count("Transcrust cue Some(Recording)")>before,
                         "Transcrust state after watcher handoff")
                print("idle",file=fixture.stdin,flush=True)
                print("Passed: private Ferritebar to Perch watcher handoff",flush=True)
            print("Passed: Transcrust transitions, engine radio, correction and watcher ownership",flush=True)
        msg("task-add")
        run(keyboard,"-s","400","fixturetask","-k","Return","-k","Escape")
        wait_for(lambda:"fixturetask" in content("history/todo.json"),"task capture")
        released(8 if fixture else 6)
        msg("scratchpad")
        run(keyboard,"-s","400","fixturenote","-M","ctrl","-k","Return","-m","ctrl")
        entry=date.today().strftime("[%m-%d-%Y]\n\nfixturenote\n\n")
        wait_for(lambda:content("syncthing/scratchpad.md")=="original\n\n"+entry,"note append")
        msg("append")
        run(keyboard,"-s","2300","-k","Escape")
        assert content("syncthing/scratchpad.md")=="original\n\n"+entry*2
        wait_for(lambda:"fixturenote" in content("history/notes.json"),"scratchpad")
        released(9 if fixture else 7)
        msg("search")
        run(keyboard,"-s","400","perchfixturexyz search","-s","200","-k","Return")
        wait_for(lambda:content("opened-url").strip()=="https://duckduckgo.com/?q=perchfixturexyz+search","DuckDuckGo URL")
        run(keyboard,"-s","200","-k","Escape")
        released(10 if fixture else 8)
        if shutil.which("alacritty") and shutil.which("lswt"):
            client_env=dict(env,LIBGL_ALWAYS_SOFTWARE="1",WAYLAND_DEBUG="")
            def windows():
                return sp.check_output(["lswt","-j"],env=client_env,text=True,timeout=3)
            for title in ("TargetOne","TargetTwo"):
                if title=="TargetTwo" and grouped:
                    keybind("Tab","logo")
                    sleep(.4)
                clients.append(sp.Popen(["alacritty","--config-file","/dev/null","--title",title,
                    "--class","perchfixture","-e","bash","-c",
                    'read -r line; printf "%s %s" "$0" "$line" > "$HOME/received"; sleep 15',title],env=client_env,
                    stdout=(root/"client").open("w"),stderr=sp.STDOUT))
                wait_for(lambda:title in windows(),"native window "+title)
            sleep(.3)
            keybind("f")
            wait_for(lambda:"Window list: 2 handles" in content("log"),"window list")
            wait_for(lambda:"Switcher icons resolved: 1/1" in content("log"),"one shared switcher icon")
            assert "YAMIS/apps/scalable/perchfixture.svg" in content("log")
            if os.environ.get("PERCH_SMOKE_DIR"):
                sleep(.5)
                run("grim","-g","340,0 600x290",Path(os.environ["PERCH_SMOKE_DIR"])/"switcher.png")
            if grouped:
                for index in [0,1]:
                    assert f"Window workspace index {index}" in content("log"),"missing workspace "+str(index)
                print("Passed: workspace membership for windows on two desktops",flush=True)
            run(keyboard,"-s","400","1")
            sleep(.5)
            run(keyboard,"keyboardproof","-k","Return")
            wait_for(lambda:content("received")=="TargetOne keyboardproof","switch to first same-app window "+content("received"))
            print("Passed: keyboard input reached the first of two same-app windows")
        # Observe the actual threads on both sides of a live configuration change.
        def workers():
            names=[]
            for path in Path(f"/proc/{app.pid}/task").glob("*/comm"):
                try:
                    names.append(path.read_text().strip())
                except FileNotFoundError:
                    pass
            return names
        pollers={"taskmgr-poll","sys-poll","clip-poll"}
        if fixture:
            pollers.add("notif-mon")
        assert "mpris-poll" not in workers()
        assert pollers.issubset(workers())
        def change_modules(names):
            tmp=cfg/"new.toml"
            tmp.write_text("panels = "+json.dumps(names)+"\n")
            tmp.replace(cfg/"config.toml")
        for iteration in range(2):
            msg("scratchpad")
            run(keyboard,"-s","300","newdraft")
            change_modules([])
            wait_for(lambda:pollers.isdisjoint(workers()),"module workers stopped")
            assert "compact-poll" in workers()
            assert status()["modules"]==[]
            wait_for(lambda:content("history/notes.json").count("newdraft")==iteration+1,"draft saved on unload")
            before=content("syncthing/scratchpad.md")
            msg("append")
            wait_for(lambda:content("log").count("Disabled panel Notes")>=iteration+1,"disabled notes IPC")
            assert content("syncthing/scratchpad.md")==before
            change_modules(["notes","controls","taskmgr","notifications","clipboard"])
            wait_for(lambda:pollers.issubset(workers()),"module workers restored")
            assert all(workers().count(name)==1 for name in pollers)
        print("Passed: two live panel unload/reload cycles, draft flush, disabled IPC and worker shutdown")
        change_modules([])
        wait_for(lambda:pollers.isdisjoint(workers()),"empty configuration")
        (cfg/"config.toml").write_text("panels = [")
        wait_for(lambda:"Keeping current configuration" in content("log"),"invalid config rejected")
        assert pollers.isdisjoint(workers())
        change_modules([])
        msg("quit")
        assert app.wait(timeout=4)==0 and not (root/"linux-perch.sock").exists()
        if shutil.which("day-tui"):
            original=content("history/todo.json")
            vault=root/"Tasks"
            vault.mkdir()
            env["DAYLIGHT_TASKS_DIR"]=str(vault)
            env["WAYLAND_DEBUG"]="client"
            def snapshot():
                return json.loads(sp.check_output(["day-tui","--vault",vault,"--list"],env=env))["result"]["rows"]
            assert snapshot()==[]
            run("day-tui","--vault",vault,"--add","laundry","--tag","prior","--body","Retain this body","--day","2026-01-01")
            existing=vault/"laundry.md"
            shutil.copyfile(existing,root/"before-history.md")
            run("day-tui","--vault",vault,"--complete","laundry.md","--day","2026-01-01")
            shutil.copyfile(existing,root/"before-reuse.md")
            app=sp.Popen([binary,"--backend","wayland","--compact","--daylight","--no-dock",
                          "--keep-system-notifications","--smoke-exit-ms","30000"],
                         env=env,stdout=(root/"daylog").open("w"),stderr=sp.STDOUT)
            wait_for(lambda:"Compact readings" in content("daylog"),"DayLight startup",10)
            assert pollers.isdisjoint(workers())
            assert "Loaded panels []" in content("daylog")
            if fixture:
                wait_for(lambda:"Tray added transcrust" in content("daylog"),"independent tray with no panels")
                sleep(3)
                memory={line.split()[0]:int(line.split()[1]) for line in
                        Path(f"/proc/{app.pid}/smaps_rollup").read_text().splitlines()
                        if line.startswith(("Rss:", "Pss:", "SwapPss:"))}
                print("Compact Perch with tray, no panels (KiB)",memory,flush=True)
            msg("task-add")
            wait_for(lambda:"Disabled panel Todo" in content("daylog"),"disabled task IPC")
            change_modules(["todo"])
            wait_for(lambda:"Loaded panels [Todo]" in content("daylog"),"enable DayLight on reload")
            msg("task-add")
            wait_for(lambda:any("wl_keyboard@" in line and ".enter," in line for line in content("daylog").splitlines()),"DayLight focus",8)
            run(keyboard,"-s","500","laundry #house","-k","Return")
            wait_for(lambda:any("house" in row["tags"] for row in snapshot()),"DayLight tagged capture")
            rows=snapshot()
            assert len(rows)==1 and rows[0]["title"]=="laundry" and rows[0]["id"]=="laundry.md"
            assert set(rows[0]["tags"])=={"task","prior","house"}
            assert list(vault.glob("*.md"))==[existing]
            assert "Retain this body" in existing.read_text() and "2026-01-01" in existing.read_text()
            print("Passed: laundry #house reused laundry.md with its body, tags and previous completion intact")
            run(keyboard,"-s","400","-k","Down","l","-s","100","0","-k","Return","-k","Escape")
            assert snapshot()[0]["minutes"]==0
            run(keyboard,"l","-s","100","25 folding","-k","Return")
            wait_for(lambda:snapshot()[0]["minutes"]==25,"DayLight minutes with note")
            assert "note: folding" in existing.read_text()
            run(keyboard,"-s","400","-k","Down","l","-s","100","5","-k","Return")
            wait_for(lambda:snapshot()[0]["minutes"]==30,"DayLight minutes without note")
            assert len(snapshot())==1 and not snapshot()[0]["completed"]
            print("Passed: cancelled invalid log, then logged 25 folding and 5 minutes on laundry")
            shutil.copyfile(vault/snapshot()[0]["id"],root/"before-completion.md")
            run(keyboard,"-s","400","-k","Down","-k","Return")
            wait_for(lambda:snapshot()[0]["completed"],"DayLight completion")
            assert original==content("history/todo.json")
            msg("quit")
            assert app.wait(timeout=5)==0
            print("Passed: DayLight capture and completion in a temporary vault, local checklist unchanged")
        print("Passed: private compositor, six bindings, module cycling, dismissal, IPC, single instance, picker, Nord, Wi-Fi, theme replacement, focus release, visibility, power, services, read-only Tailscale, cleanup")
    finally:
        for proc in (*clients,fixture,app,bar,seat,compositor,bus):
            if proc and proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


with TemporaryDirectory(prefix="perch-check-") as directory:
    check(Path(directory))
