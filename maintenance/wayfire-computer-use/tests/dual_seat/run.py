"""Run with the repository Python. No input is sent to the host compositor."""
from pathlib import Path
import subprocess as sp
import tempfile
import time
from urllib.parse import quote

HERE = Path(__file__).resolve().parent
root = Path(tempfile.mkdtemp(prefix="wf-dual-"))
print(root, flush=True)
for src, out, libs, flags in [
    ("probe.cpp", "libseat_probe.so", ["wayfire", "xkbcommon"], ["-shared", "-fPIC"]),
    ("fixture.cpp", "gtk", ["gtk+-3.0"], []),
    ("fixture.cpp", "qt", ["Qt6Widgets"], ["-DUSE_QT", "-fPIC"]),
]:
    opts = sp.check_output(["pkg-config", "--cflags", "--libs", *libs], text=True).split()
    sp.run(["g++", "-std=c++20", *flags, HERE/src, "-o", root/out, *opts], check=True)

html = """<title>AgentProbe</title><script>
onmousedown=()=>document.title+=' down'
onmouseup=()=>document.title+=' up'
onmousemove=e=>{ if(e.buttons)document.title+=' drag' }
onkeydown=e=>document.title+=' '+e.key
</script>"""
for toolkit in ("gtk", "qt", "chromium", "control"):
    case = root/toolkit.upper()
    case.mkdir(mode=0o700)
    env = dict(PATH="/usr/bin", HOME=str(case), XDG_RUNTIME_DIR=str(case),
               WLR_BACKENDS="headless", WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman",
               WLR_LIBINPUT_NO_DEVICES="1", WAYFIRE_PLUGIN_PATH=str(root),
               GDK_BACKEND="wayland", QT_QPA_PLATFORM="wayland", LANG="C.UTF-8")
    config = case/"wayfire.ini"
    config.write_text("[core]\nplugins = seat_probe\nxwayland = false\n")
    processes = []

    def launch(name, command):
        with (case/name).open("w") as stdout, (case/(name+".log")).open("w") as stderr:
            processes.append(sp.Popen(command, stdout=stdout, stderr=stderr, env=env))

    def wait(test):
        deadline = time.monotonic() + 10
        while not test():
            if any(p.poll() is not None for p in processes) or time.monotonic() > deadline:
                raise RuntimeError(f"Inspect {case}")
            time.sleep(.05)

    try:
        launch("wf", ["/usr/bin/wayfire", "-c", config])
        wait(lambda: any(p.is_socket() for p in case.glob("wayland-*")))
        env["WAYLAND_DISPLAY"], = [p.name for p in case.glob("wayland-*") if p.is_socket()]
        launch_info = sp.check_output(["wayland-info"], env=env, text=True, timeout=4)
        (case/"info").write_text(launch_info)
        if not all(f"name: {name}\n\tcapabilities: pointer keyboard" in launch_info
                   for name in ("default", "agent")):
            raise RuntimeError(f"Seat enumeration failed in {case}")
        env["WAYLAND_DEBUG"] = "client"
        user = "chromium" if toolkit == "control" else "gtk"
        agent = "gtk" if toolkit == "control" else toolkit
        for side, app in [("user", user), ("agent", agent)]:
            title = side.capitalize() + "Probe"
            if app == "chromium":
                page = html.replace("AgentProbe", title)
                launch(side, ["chromium", "--ozone-platform=wayland", "--no-first-run",
                              "--disable-background-networking", "--user-data-dir="+str(case/"profile"),
                              "--app=data:text/html,"+quote(page, safe="")])
            else:
                launch(side, [root/app, title])
        wait(lambda: "PROBE_DONE" in (case/"wf.log").read_text())
        log = (case/"wf.log").read_text()
        if "PROBE_FOCUS_MISMATCH" in log:
            raise RuntimeError(f"Focus changed in {case}")
        titles = log.split("PROBE_DONE ")[1].splitlines()[0].split(" | ")
        for side, app, key, title in (("user", user, "a", titles[0]), ("agent", agent, "b", titles[1])):
            events = title.split()[1:] if app == "chromium" else (case/side).read_text().splitlines()
            print(toolkit, side, app, events, flush=True)
            if toolkit == "chromium" and side == "agent" and not events:
                print("Chromium did not handle the second seat", flush=True)
                continue
            if events != ["down", "up", "down", "drag", key, "up", key]:
                raise RuntimeError(f"Unexpected {side} events in {case}")
    finally:
        for child in reversed(processes):
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=3)
                except sp.TimeoutExpired:
                    child.kill()
                    child.wait()
