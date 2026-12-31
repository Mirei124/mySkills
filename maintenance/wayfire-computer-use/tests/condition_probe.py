"""Exercise bounded read-only conditions in the private GTK fixture."""

import asyncio
import json
from pathlib import Path
import sys
import threading
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli, finish, start_call


def wait_for_condition(kind, timeout_ms=3500, **arguments):
    return {"type": "wait_for", "condition": {"kind": kind, **arguments}, "timeout_ms": timeout_ms}


def exercise_conditions(root, env, binary, output, view, ipc, launch, wait_until):
    fixture = root / "fixture-state.json"
    window = {"id": view["id"], "pid": view["pid"]}

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    def named(role, name):
        return {"window": window, "role": role, "name": name}

    def passed(result, previous):
        assert result["status"] == "ok" and result["sends_input"] is False, result
        assert result["action_executed"] is False and result["observation_id"] != previous["observation_id"], result
        assert Path(result["screenshot_path"]).read_bytes().startswith(b"\x89PNG")

    ready = call("start", "--output", output, "--auto-select-output")
    assert ready["status"] == "ready", ready
    frames = {}
    try:
        tree = call("ui", "tree", "--window-id", str(view["id"]))
        selected = next(row for row in tree.get("nodes", []) if row["name"] == "Export choice")
        assert "Selected" not in selected["states"], selected
        scenarios = {
            "condition-text": wait_for_condition("text_visible", window=window, text="Ready for export"),
            "condition-disappear": wait_for_condition("control_disappeared", control=named("button", "Temporary control")),
            "condition-select": wait_for_condition("selected", control=named(selected["role"], selected["name"])),
            "condition-value": wait_for_condition("value_changed", control=named("slider", "Export level")),
        }
        frame = ready
        for marker, action in scenarios.items():
            trigger = threading.Timer(.55, fixture.with_suffix(f".{marker}").touch)
            trigger.start()
            try:
                result = act(frame, action)
            finally:
                trigger.join()
            passed(result, frame)
            frame = frames[marker] = result

        motion = {"x": 100, "y": 100, "width": 700, "height": 350}
        result = act(frame, wait_for_condition("region_changed", region=motion))
        passed(result, frame)
        frame = frames["region_changed"] = result
        quiet = {"x": 1700, "y": 850, "width": 100, "height": 100}
        timeout = act(frame, wait_for_condition("region_changed", timeout_ms=350, region=quiet))
        assert timeout["code"] == "CONDITION_WAIT_TIMEOUT" and timeout["action_executed"] is False, timeout
        assert call("status")["observation_id"] == frame["observation_id"]

        second_state = root / "condition-window.json"
        second = launch("condition-window", [
            sys.executable, str(Path(__file__).with_name("desktop_fixture.py")),
            "--state", str(second_state),
        ])
        wait_until(second_state.exists)
        title = json.loads(second_state.read_text())["title"]
        wait_until(lambda: any(row.get("title") == title and row["pid"] > 0 for row in ipc("window-rules/list-views")))
        second_view = next(row for row in ipc("window-rules/list-views") if row.get("title") == title)
        moved = ipc("window-rules/configure-view", {"id": second_view["id"], "output_id": view["output-id"],
            "geometry": {"x": 950, "y": 100, "width": 700, "height": 400},
            "tiled-edges": 0, "fullscreen": False})
        assert moved["result"] == "ok", moved
        closed = wait_for_condition("window_closed", window={"id": second_view["id"], "pid": second_view["pid"]})
        pending = start_call(binary, env, "act", body=act_request(frame, closed))
        time.sleep(.4)
        assert pending.poll() is None, finish(pending)
        second.terminate()
        second.wait(timeout=5)
        frames["window_closed"] = finish(pending)
        passed(frames["window_closed"], frame)

        never = wait_for_condition("text_visible", timeout_ms=20_000, window=window, text="Unobtainable text")
        pending = start_call(binary, env, "act", body=act_request(frames["window_closed"], never))
        time.sleep(.3)
        assert pending.poll() is None, finish(pending)
        stopped = call("stop")
        cancelled = finish(pending)
        assert stopped == {"status": "stopped", "errors": []} and cancelled["code"] == "ACTION_CANCELLED"
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            await tool("wayfire_start", {"output": output, "auto_select_output": True})
            ready, _ = await tool("wayfire_act", {"action": {"type": "observe_view",
                "view": {"region": motion, "max_width": 350}}})
            ready, _ = image_call(ready)
            region = {"x": 0, "y": 0, "width": ready["width"], "height": ready["height"]}
            changed, _ = await tool("wayfire_act", {"action": wait_for_condition("region_changed", region=region)})
            frame, _ = image_call(changed)
            assert frame["status"] == "ok" and frame["sends_input"] is False
            assert frame["width"] == 1920 and frame["observation_id"] != ready["observation_id"]
            await tool("wayfire_stop")
            return frame

    mcp_frame = asyncio.run(mcp_case())
    (root / "conditions.json").write_text(json.dumps({
        "transitions": frames, "timeout": timeout, "cancelled": cancelled, "mcp_cropped_change": mcp_frame,
    }, indent=2) + "\n")
