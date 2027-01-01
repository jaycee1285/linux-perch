"""Private SartWC notification and tray smoke. No live bus or compositor access."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep

binary = Path(sys.argv[1]).resolve()
repo = Path(__file__).resolve().parents[1]
fixture = Path(os.environ.get("PERCH_TRAY_FIXTURE",repo/"target/tray-fixture/debug/perch-tray-fixture")).resolve()
name = "org.freedesktop.Notifications"
object_path = "/org/freedesktop/Notifications"


def test(root):
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               XDG_CONFIG_HOME=str(root), XDG_DATA_HOME=str(root/"data"),
               XDG_STATE_HOME=str(root/"state"), LINUX_PERCH_DATA_DIR=str(root/"history"),
               LINUX_PERCH_CONFIG_DIR=str(root/"config"), WAYLAND_DISPLAY="wayland-0",
               WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1",
               DBUS_SESSION_BUS_ADDRESS="unix:path="+str(root/"bus"),
               DBUS_SYSTEM_BUS_ADDRESS="unix:path="+str(root/"missing"),
               RUST_LOG="linux_perch=debug", PATH=str(root)+":"+os.environ["PATH"])
    for key in ("DISPLAY","WAYLAND_SOCKET"):
        env.pop(key,None)
    (root/"perch").symlink_to(binary)
    (root/"config").mkdir()
    cfg=root/"config/config.toml"
    cfg.write_text('panels=["notifications","notes","todo","search"]\n[notifications]\nclaim_daemon=true\nsuppress_system_popups=false\n')
    (root/"autostart").touch()
    keys=(repo/"packaging/sartwc-compact.xml").read_text()
    (root/"rc.xml").write_text(f"<labwc_config>{keys}</labwc_config>")
    (root/"bus.conf").write_text(f"""<busconfig><type>session</type><listen>unix:path={root}/bus</listen>
    <auth>EXTERNAL</auth><policy context="default"><allow user="{os.getuid()}"/>
    <allow own="*"/><allow send_destination="*" eavesdrop="true"/>
    <allow receive_sender="*" eavesdrop="true"/></policy></busconfig>""")
    children=[]
    def start(*args,log="log"):
        proc=sp.Popen(args,env=env,stdin=sp.PIPE,stdout=(root/log).open("a"),stderr=sp.STDOUT)
        children.append(proc)
        return proc
    def run(*args):
        return sp.check_output(args,env=env,text=True,timeout=5).strip()
    def read(path="log"):
        return (root/path).read_text() if (root/path).exists() else ""
    def status():
        return json.loads(run(binary,"msg","status","--json"))
    def wait(predicate,label):
        end=monotonic()+6
        while not predicate():
            if monotonic()>end:
                raise RuntimeError(label+"\n"+read()[-1300:]+"\n"+read("signals")[-550:])
            sleep(.07)
    def capture(label):
        sleep(.4)
        run("grim","-g","340,0 600x290",root/(label+".png"))
        if "PERCH_SMOKE_DIR" in env:
            (Path(env["PERCH_SMOKE_DIR"])/(label+".png")).write_bytes((root/(label+".png")).read_bytes())
    def send(title,body,*args):
        return run("notify-send","--app-name=Perch test","-p",*args,title,body)
    def call(method,*args):
        return run("gdbus","call","--session","--dest",name,"--object-path",object_path,"--method",name+"."+method,*args)
    def hist():
        return json.loads(read("history/notifications.json") or "[]")
    try:
        start("dbus-daemon","--config-file="+str(root/"bus.conf"),"--nofork")
        wait(lambda:(root/"bus").is_socket(),"private bus")
        start("labwc","-C",root)
        wait(lambda:(root/"wayland-0").is_socket(),"private compositor")
        start("wtype","-s","60000")
        sleep(.25)
        app=start(binary,"--backend","wayland","--compact","--no-dock","--keep-system-notifications","--smoke-exit-ms","55000")
        wait(lambda:"Serving org.freedesktop.Notifications" in read(),"daemon")
        assert "Perch" in call("GetServerInformation")
        assert "actions" in call("GetCapabilities")
        start("gdbus","monitor","--session","--dest",name,"--object-path",object_path,log="signals")
        sleep(.5)
        capture("empty")
        tray=start(fixture)
        wait(lambda:"Tray added transcrust" in read(),"tray")
        snapshot=status()
        assert snapshot["pid"]==app.pid and snapshot["notifications"]["owner"]
        assert "transcrust" in snapshot["tray"] and not snapshot["open"]
        capture("occupied")
        assert (root/"occupied.png").read_bytes()!=(root/"empty.png").read_bytes()
        run("wlrctl","pointer","move","-2000","-2000")
        run("wlrctl","pointer","move","734","17")
        sleep(.45)
        run("wlrctl","pointer","click","left")
        wait(lambda:"Shortcut Tray" in read(),"direct tray menu")
        run("wtype","-s","350","-k","Escape")
        run("wlrctl","pointer","move","-50","400")
        sleep(.5)
        first=send("Laundry","First version","-t","0")
        assert send("Laundry","Fold the towels before dinner.","-r",first,"-t","0")==first
        wait(lambda:len(hist())==1 and "Fold" in hist()[0]["body"],"replace")
        second=send("Work log","Laundry   25 minutes\nKitchen   10 minutes","-t","0")
        def pause(state):
            run("wtype","-M","alt","-k","n","-m","alt")
            wait(lambda:"Banners paused: "+state in read(),"pause "+state)
            sleep(.45)
        def cards():
            return sp.check_output(["grim","-g","440,60 400x170","-"],env=env)
        # Keep unread cards and expire temporary ones while hidden.
        capture("stack")
        visible=cards()
        pause("true")
        snapshot=status()
        assert snapshot["notifications"]["paused"] and snapshot["notifications"]["pending"]==2
        assert not snapshot["notifications"]["visible"] and not snapshot["open"]
        assert "Laundry" not in json.dumps(snapshot)
        capture("paused")
        hidden=cards()
        assert visible!=hidden
        exp=send("Paused","Temporary","-t","300","--transient")
        wait(lambda:f"uint32 {exp}, uint32 1" in read("signals"),"paused expiry")
        assert cards()==hidden and all(n["unread"] for n in hist())
        pause("false")
        assert cards()==visible
        print("Passed: Alt+N hides and restores cards without dismissing or marking read",flush=True)
        call("CloseNotification",second)
        wait(lambda:f"uint32 {second}, uint32 3" in read("signals"),"close")
        exp=send("Timeout","Temporary","-t","250","--transient")
        wait(lambda:f"uint32 {exp}, uint32 1" in read("signals"),"expire")
        assert len(hist())==2
        persistent=send("Second","Dismiss both","-t","0")
        sleep(.2)
        run("wtype","-k","Alt_R")
        wait(lambda:all(f"uint32 {i}, uint32 2" in read("signals") for i in [first,persistent]),"Right Alt")
        assert all(not n["unread"] for n in hist())
        capture("dismissed")
        print("Passed: replacement, explicit close, expiry, transient history, Right Alt dismiss-all",flush=True)
        action=start("notify-send","--action=answer=Open","--wait","-t","0","Action test","Click the action",log="action")
        wait(lambda:hist()[0]["title"]=="Action test","action ready")
        capture("action-card")
        run("wlrctl","pointer","move","-2000","-2000")
        run("wlrctl","pointer","move","640","128")
        run("wlrctl","pointer","click","left")
        wait(lambda:action.poll() is not None,"action click")
        assert "answer" in read("action") and "ActionInvoked" in read("signals")
        print("Passed: notification action delivered to notify-send",flush=True)
        tray.terminate()
        tray.wait(timeout=3)
        sleep(.4)
        assert not status()["tray"]
        capture("vacated")
        assert (root/"vacated.png").read_bytes()!=(root/"occupied.png").read_bytes()
        for key,cmd in [("i","Notifications"),("d","TaskAdd"),("s","Search"),("n","Scratchpad"),("a","Tray"),("space","Modules")]:
            before=read().count("Shortcut "+cmd)
            run("wtype","-M","logo","-k",key,"-m","logo")
            wait(lambda:read().count("Shortcut "+cmd)>before,cmd)
            run("wtype","-s","200","-k","Escape","-s","200")
        run(binary,"msg","quit")
        assert app.wait(timeout=4)==0
        print("Passed: Super shortcuts and tray registration",flush=True)
    finally:
        for child in reversed(children):
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=3)

with TemporaryDirectory(prefix="perch-notices-") as folder:
    test(Path(folder))
