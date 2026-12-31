"""Measure scripted desktop tasks and verify their effects in private apps."""

import ast
import asyncio
from contextlib import contextmanager
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time
from urllib.parse import quote

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli


def target(view):
    return {"id": view["id"], "pid": view["pid"]}


def keypress(*keys):
    return {"type": "keypress", "keys": list(keys)}


def type_text(text, clipboard=False):
    return {"type": "type", "text": text, "via_clipboard": clipboard}


def click(x, y):
    return {"type": "click", "button": "left", "x": x, "y": y}


def now():
    return time.perf_counter()


class Trace:
    def __init__(self, binary, env, output, caller):
        self.binary, self.env, self.output, self.caller = binary, env, output, caller
        self.frame = None
        self.calls = []
        self.recoveries = 0
        self.wrong_targets = 0

    def record(self, name, result, elapsed):
        self.calls.append({
            "call": name, "status": result.get("status"), "error": result.get("code"),
            "image": bool(result.get("screenshot_path")), "ms": round(elapsed * 1000, 2),
        })
        if result.get("screenshot_path"):
            assert Path(result["screenshot_path"]).read_bytes().startswith(b"\x89PNG")
            self.frame = result
        return result

    def call(self, *args, body=None, ok=None):
        start = now()
        result = cli(self.binary, self.env, *args, body=body)
        self.record(body["action"]["type"] if body else " ".join(args[:2]), result, now() - start)
        if ok is not None:
            assert result["status"] == ok, result
        return result

    def start(self):
        self.call("start", "--output", self.output, "--auto-select-output", ok="ready")

    def stop(self):
        stopped = self.call("stop", ok="stopped")
        assert stopped["errors"] == [], stopped

    def act(self, action, guarded=None, ok="ok"):
        return self.call("act", body=act_request(self.frame, action, guarded), ok=ok)

    def focus(self, view):
        self.call("toplevel", "focus", "--id", str(view["id"]), "--pid", str(view["pid"]),
                  "--session-id", self.frame["session_id"], ok="focused")

    async def tool(self, invoke, name, arguments=None):
        start = now()
        result, _ = await invoke(name, arguments)
        elapsed = now() - start
        if len(result["content"]) == 2 and result["content"][1]["type"] == "image":
            metadata, data = image_call(result)
            assert data.startswith(b"\x89PNG")
        else:
            metadata = result.get("structuredContent") or json.loads(result["content"][0]["text"])
        return self.record(name, metadata, elapsed)


def benchmark_tasks(root, env, binary, output, primary, ipc):
    output_id = primary["output-id"]
    report = {"method": "scripted", "model_calls": 0, "output": output, "resolution": [1920, 1080], "tasks": {}}
    fixture = root / "fixture-state.json"

    def text(path):
        return json.loads(path.read_text())["text"]

    def view_for(matches):
        end = now() + 10
        while now() < end:
            views = [row for row in ipc("window-rules/list-views") if row.get("pid", -1) > 0 and matches(row)]
            assert len(views) <= 1, views
            if views:
                return views[0]
            time.sleep(.05)
        raise RuntimeError("TASK_WINDOW_NOT_MAPPED")

    def place(view, x):
        moved = ipc("window-rules/configure-view", {"id": view["id"], "output_id": output_id,
            "geometry": {"x": x, "y": 100, "width": 700, "height": 400},
            "tiled-edges": 0, "fullscreen": False})
        assert moved["result"] == "ok", moved

    @contextmanager
    def launch(name, command, child_env=env):
        with (root / f"task-{name}.log").open("w") as log:
            process = subprocess.Popen(command, env=child_env, stdout=log, stderr=log, start_new_session=True)
        try:
            yield process
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

    def save_cli(trace):
        trace.start()
        try:
            trace.focus(primary)
            trace.act(click(300, 213))
            expected = text(fixture) + "Scripted CLI document"
            trace.act(type_text("Scripted CLI document"), target(primary))
            trace.call("ui", "wait", "--window-id", str(primary["id"]), "--name", "Save document",
                       "--state", "enabled", "--timeout-ms", "5000", ok="ok")
            joint = trace.act({"type": "observe_window", "window": target(primary)})
            button = next(row for row in joint["controls"] if row["name"] == "Save document")
            trace.act({"type": "click_element", "element_ref": button["element_ref"]})
            assert fixture.with_suffix(".saved-document.txt").read_text() == expected
        finally:
            trace.stop()

    async def save_mcp(trace):
        async with mcp(binary, env) as tool:
            await trace.tool(tool, "wayfire_start", {"output": output, "auto_select_output": True})
            try:
                await trace.tool(tool, "wayfire_toplevel_focus", target(primary))
                await trace.tool(tool, "wayfire_act", {"action": click(300, 213)})
                expected = text(fixture) + " and MCP"
                await trace.tool(tool, "wayfire_act", {"action": type_text(" and MCP"), "target": target(primary)})
                await trace.tool(tool, "wayfire_ui_wait", {"window_id": primary["id"],
                    "name": "Save document", "state": "enabled", "timeout_ms": 5000})
                joint = await trace.tool(tool, "wayfire_act", {"action": {"type": "observe_window", "window": target(primary)}})
                button = next(row for row in joint["controls"] if row["name"] == "Save document")
                await trace.tool(tool, "wayfire_act", {"action": {"type": "click_element", "element_ref": button["element_ref"]}})
                assert fixture.with_suffix(".saved-document.txt").read_text() == expected
            finally:
                await trace.tool(tool, "wayfire_stop")

    def switching(trace):
        second_path = root / "task-switching-fixture.json"
        title = "Scripted task secondary editor"
        with launch("switch", [sys.executable, str(Path(__file__).with_name("desktop_fixture.py")),
            "--state", str(second_path)], {**env, "WF_FIXTURE_TITLE": title}):
            second = view_for(lambda row: row["title"] == title)
            place(second, 950)
            trace.start()
            try:
                trace.focus(second)
                trace.act(click(1140, 213))
                trace.act(type_text("Second editor"), target(second))
                original = text(fixture)
                assert ipc("window-rules/focus-view", {"id": primary["id"]})["result"] == "ok"
                rejected = trace.act(type_text("wrong editor"), target(second), ok="error")
                assert rejected["code"].startswith("FOCUS_GUARD") and rejected["action_executed"] is False
                if text(fixture) != original:
                    trace.wrong_targets += 1
                trace.focus(second)
                trace.recoveries += 1
                trace.act(type_text(" recovered"), target(second))
                assert text(fixture) == original and text(second_path) == "Second editor recovered"
            finally:
                trace.stop()

    def file_manager(trace):
        initial = root / "isolated-source"
        destination = root / "isolated-destination"
        initial.mkdir()
        destination.mkdir()
        with launch("dolphin", ["dolphin", "--new-window", str(initial)], {**env, "QT_QPA_PLATFORM": "wayland"}):
            view = view_for(lambda row: "isolated-source" in row["title"])
            place(view, 140)
            trace.start()
            try:
                trace.focus(view)
                trace.act(keypress("CTRL", "L"), target(view))
                trace.act(type_text(str(destination), True), target(view))
                trace.act(keypress("ENTER"), target(view))
                opened = trace.call("toplevel", "wait", "--title-regex", "isolated-destination",
                                    "--timeout", "5", ok="ok")
                assert opened["toplevel"]["id"] == view["id"], opened
            finally:
                trace.stop()

    def browser(trace, application):
        title = "Scripted task " + application
        page = """<meta charset=utf-8><title>""" + title + """</title>
<button onclick="field.focus();document.title='Editing fixture'">Edit local form</button>
<input id="field" oninput="document.title='Draft '+this.value">
<button onclick="document.title='Submitted '+field.value">Submit local form</button>"""
        url = "data:text/html;charset=utf-8," + quote(page, safe="")
        address = subprocess.check_output([
            "gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
            "--method", "org.a11y.Bus.GetAddress",
        ], env=env, text=True)
        browser_env = {**env, "AT_SPI_BUS_ADDRESS": ast.literal_eval(address)[0], "ACCESSIBILITY_ENABLED": "1"}
        switches = ["--ozone-platform=wayland", "--force-renderer-accessibility=complete",
                    "--disable-background-networking", "--no-first-run",
                    "--user-data-dir=" + str(root / f"{application}-task-profile")]
        if application == "chromium":
            command = [application, *switches, "--app=" + url]
        else:
            example = root / "task-electron.cjs"
            example.write_text("const {app,BrowserWindow}=require('electron'); let win;"
                               "app.whenReady().then(()=>{app.setAccessibilitySupportEnabled(true);"
                               "win=new BrowserWindow({width:700,height:400});win.loadURL(" + json.dumps(url) + ");});")
            command = [application, *switches, str(example)]
        with launch(application, command, browser_env):
            view = view_for(lambda row: row["title"] == title)
            place(view, 140)
            trace.start()
            try:
                trace.focus(view)

                def find(name):
                    found = trace.call("ui", "find", "--window-id", str(view["id"]), "--role", "button",
                                       "--name", name, ok="ok")
                    assert len(found["nodes"]) == 1, found
                    return found["nodes"][0]["center"]

                trace.act(click(**find("Edit local form")))
                trace.act(type_text("Example form", True), target(view))
                trace.act(click(**find("Submit local form")))
                submitted = trace.call("toplevel", "wait", "--title-regex", "^Submitted Example form$",
                                       "--timeout", "5", ok="ok")
                assert submitted["toplevel"]["id"] == view["id"], submitted
            finally:
                trace.stop()

    plan = [
        ("gtk-edit-and-delayed-save-cli", "cli", save_cli, None),
        ("gtk-edit-and-delayed-save-mcp", "mcp", lambda trace: asyncio.run(save_mcp(trace)), None),
        ("gtk-window-switch-and-recovery", "cli", switching, None),
        ("dolphin-folder-navigation", "cli", file_manager, "dolphin"),
        ("chromium-local-form", "cli", lambda trace: browser(trace, "chromium"), "chromium"),
        ("electron-local-form", "cli", lambda trace: browser(trace, "electron"), "electron"),
    ]
    subprocess.run(["gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
        "--method", "org.freedesktop.DBus.Properties.Set", "org.a11y.Status", "IsEnabled", "<true>"],
        env=env, check=True, capture_output=True)
    for name, caller, run, executable in plan:
        trace = Trace(binary, env, output, caller)
        elapsed = now()
        failure = None
        if executable is not None and shutil.which(executable) is None:
            status = "skipped"
            failure = f"{executable} executable unavailable"
        else:
            try:
                run(trace)
                status = "passed"
            except Exception as error:
                status = "failed"
                failure = str(error) or type(error).__name__
        report["tasks"][name] = {
            "status": status, "caller": caller, "seconds": round(now() - elapsed, 3),
            "calls": len(trace.calls), "images": sum(call["image"] for call in trace.calls),
            "wrong_targets": trace.wrong_targets, "recoveries": trace.recoveries,
            "failure": failure, "trace": trace.calls,
        }
        (root / "task-benchmark.json").write_text(json.dumps(report, indent=2) + "\n")
    failing = [name for name in report["tasks"] if name.startswith("gtk-") and report["tasks"][name]["status"] != "passed"]
    assert not failing, (failing, root / "task-benchmark.json")
