"""Exercise guarded input and accessible button readiness on the private desktop."""
import json
from pathlib import Path
import subprocess
import sys
import threading
import time
import uuid


def cli(binary, env, *args, body=None):
    response = subprocess.run(
        [binary, *args], env=env, input=json.dumps(body) if body else None,
        capture_output=True, text=True, timeout=40,
    )
    return json.loads(response.stdout)


def start_call(binary, env, *args, body=None):
    process = subprocess.Popen(
        [binary, *args], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
    )
    if body is not None:
        process.stdin.write(json.dumps(body))
    process.stdin.close()
    process.stdin = None
    return process


def finish(process):
    output, stderr = process.communicate(timeout=10)
    assert output, stderr
    return json.loads(output)


def act_request(frame, action, target=None):
    request = {
        "request_id": uuid.uuid4().hex,
        "session_id": frame["session_id"],
        "observation_id": frame["observation_id"],
        "action": action,
    }
    if target is not None:
        request["target"] = target
    return request


def focus_guard(root, env, binary, output, ipc, primary, secondary):
    primary_state = root / "fixture-state.json"
    secondary_state = root / "guard-state.json"

    def own(*args, body=None):
        return cli(binary, env, *args, body=body)

    def current(path):
        return json.loads(path.read_text())["text"]

    def change_focus(window):
        changed = ipc("window-rules/focus-view", {"id": window["id"]})
        assert changed["result"] == "ok", changed
        assert ipc("window-rules/get-focused-view")["info"]["id"] == window["id"]

    def observe(frame, stale=False):
        context = {**frame, "observation_id": None} if stale else frame
        return own("act", body=act_request(context, {"type": "screenshot"}))

    def apply(frame, action, guarded=False):
        return own("act", body=act_request(frame, action, target if guarded else None))

    def click(frame, x):
        return apply(frame, {"type": "click", "button": "left", "x": x, "y": 213})

    target = {"id": primary["id"], "pid": primary["pid"]}
    frame = own("start", "--output", output, "--auto-select-output")
    assert frame["status"] == "ready", frame
    try:
        frame = click(frame, 300)
        assert frame["focused_target"] == target, frame
        frame = apply(frame, {"type": "type", "text": "Guarded"}, guarded=True)
        assert frame["status"] == "ok" and current(primary_state) == "Guarded", frame
        frame = apply(frame, {"type": "keypress", "keys": ["End"]}, guarded=True)
        assert frame["status"] == "ok", frame
        change_focus(secondary)
        before = apply(frame, {"type": "type", "text": "Wrong"}, guarded=True)
        assert before["code"].startswith("FOCUS_GUARD"), before
        assert before["action_executed"] is False and current(secondary_state) == "", before
        assert ipc("window-rules/get-focused-view")["info"]["id"] == secondary["id"]
        assert click(frame, 300)["code"] == "STALE_OBSERVATION"

        change_focus(primary)
        frame = observe(frame, stale=True)
        subprocess.run(["wl-copy", "original clipboard"], check=True, env=env, timeout=5)
        change_focus(secondary)
        paste = apply(frame, {"type": "type", "text": "replacement", "via_clipboard": True}, guarded=True)
        assert paste["code"].startswith("FOCUS_GUARD") and paste["action_executed"] is False, paste
        clipboard = subprocess.check_output(["wl-paste", "--no-newline"], env=env, timeout=5, text=True)
        assert clipboard == "original clipboard", clipboard

        change_focus(primary)
        frame = observe(frame, stale=True)
        long_action = act_request(frame, {"type": "type", "text": "A" * 100}, target)
        running = start_call(binary, env, "act", body=long_action)
        deadline = time.monotonic() + 3
        while current(primary_state) == "Guarded" and time.monotonic() < deadline:
            time.sleep(.01)
        assert current(primary_state).startswith("GuardedA")
        change_focus(secondary)
        interrupted = finish(running)
        assert interrupted["code"].startswith("FOCUS_GUARD") and interrupted["action_executed"] is True, interrupted
        assert current(secondary_state) == ""
        assert current(primary_state).startswith("GuardedA") and len(current(primary_state)) < 107
        replay = own("act", body=long_action)
        assert replay == interrupted
        assert click(frame, 1100)["code"] == "STALE_OBSERVATION"

        frame = observe(frame, stale=True)
        frame = click(frame, 300)
        assert frame["focused_target"] == target, frame
        frame = click(frame, 1100)
        assert frame["focused_target"]["id"] == secondary["id"], frame
        frame = apply(frame, {"type": "type", "text": "legacy"})
        assert frame["status"] == "ok" and current(secondary_state) == "legacy", frame
        inaccessible = own(*button_args(secondary, 2500))
        assert inaccessible["code"].startswith("ATSPI_BUS_UNAVAILABLE"), inaccessible
        (root / "focus-guard-report.json").write_text(json.dumps({
            "before_type": before, "before_clipboard": paste, "clipboard": clipboard,
            "interrupted": interrupted, "primary_text": current(primary_state),
            "secondary_text": current(secondary_state), "unavailable_accessibility": inaccessible,
        }, indent=2))
    finally:
        stopped = own("stop")
        assert stopped == {"status": "stopped", "errors": []}, stopped


def button_args(view, timeout_ms, state="enabled", name="Save"):
    return ("ui", "wait", "--window-id", str(view["id"]), "--pid", str(view["pid"]),
            "--name", name, "--state", state, "--timeout-ms", str(timeout_ms))


def button_wait(root, env, binary, view, ready, launch, ipc, wait_for):
    fixture = root / "fixture-state.json"
    short_start = time.monotonic()
    short = cli(binary, env, *button_args(view, 1))
    short_elapsed = time.monotonic() - short_start
    assert short["code"] == "UI_WAIT_TIMEOUT" and short_elapsed < 1, short
    assert cli(binary, env, "status")["observation_id"] == ready["observation_id"]

    show = threading.Timer(.45, fixture.with_suffix(".show-button").touch)
    show.start()
    try:
        present = cli(binary, env, *button_args(view, 5000, "present"))
    finally:
        show.join()
    assert present["status"] == "ok" and present["sends_input"] is False, present
    assert "Enabled" not in present["control"]["states"], present
    assert present["observation_id"] != ready["observation_id"]
    assert Path(present["screenshot_path"]).read_bytes().startswith(b"\x89PNG")
    disabled = cli(binary, env, *button_args(view, 300))
    assert disabled["code"] == "UI_WAIT_TIMEOUT", disabled
    assert cli(binary, env, "status")["observation_id"] == present["observation_id"]

    enable = threading.Timer(.45, fixture.with_suffix(".enable-button").touch)
    enable.start()
    try:
        enabled = cli(binary, env, *button_args(view, 5000))
    finally:
        enable.join()
    assert enabled["status"] == "ok" and enabled["observation_id"] != present["observation_id"], enabled
    assert {"Enabled", "Sensitive"}.issubset(enabled["control"]["states"])
    fixture.with_suffix(".duplicate-button").touch()
    time.sleep(.2)
    duplicate = cli(binary, env, *button_args(view, 2500))
    assert duplicate["code"] == "UI_CONTROL_AMBIGUOUS", duplicate
    replaced = cli(binary, env, *button_args({**view, "pid": 1}, 2500))
    assert replaced["code"] == "UI_WINDOW_CHANGED", replaced
    replacement_state = root / "replacement-fixture.json"
    replacement = launch("replacement-fixture", [
        sys.executable, str(Path(__file__).with_name("desktop_fixture.py")),
        "--state", str(replacement_state),
    ])
    wait_for(replacement_state.exists)
    title = json.loads(replacement_state.read_text())["title"]
    wait_for(lambda: any(row.get("title") == title and row.get("pid", -1) > 0
                         for row in ipc("window-rules/list-views")))
    window = next(row for row in ipc("window-rules/list-views") if row.get("title") == title)
    moved = ipc("window-rules/configure-view", {
        "id": window["id"], "output_id": view["output-id"],
        "geometry": {"x": 900, "y": 100, "width": 700, "height": 400},
        "tiled-edges": 0, "fullscreen": False,
    })
    assert moved["result"] == "ok", moved
    pending = start_call(binary, env, *button_args(window, 5000))
    time.sleep(.3)
    assert pending.poll() is None, finish(pending)
    replacement.terminate()
    replacement.wait(timeout=5)
    changed = finish(pending)
    assert changed["code"] == "UI_WINDOW_CHANGED", changed
    assert ipc("window-rules/focus-view", {"id": view["id"]})["result"] == "ok"
    (root / "button-wait-report.json").write_text(json.dumps({
        "short_timeout": short, "short_timeout_seconds": short_elapsed, "present": present,
        "disabled_timeout": disabled, "enabled": enabled, "duplicate": duplicate,
        "identity_mismatch": replaced, "window_closed": changed,
    }, indent=2))
    return enabled


def cancel_button_wait(root, env, binary, view):
    pending = start_call(binary, env, *button_args(view, 20_000, name="Missing button"))
    time.sleep(.2)
    assert pending.poll() is None, finish(pending)
    stopped = cli(binary, env, "stop")
    cancelled = finish(pending)
    assert stopped == {"status": "stopped", "errors": []}, stopped
    assert cancelled["code"] == "ACTION_CANCELLED", cancelled
    (root / "button-wait-cancelled.json").write_text(json.dumps(cancelled, indent=2))
