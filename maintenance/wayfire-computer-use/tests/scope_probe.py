"""Verify a scoped session uses actual compositor input destinations."""

import asyncio
import json

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli


def exercise_scope(root, env, binary, output, ipc, primary, secondary):
    primary_fixture = root / "fixture-state.json"
    other_fixture = root / "guard-state.json"
    allowed = {"id": primary["id"], "pid": primary["pid"]}
    denied = {"id": secondary["id"], "pid": secondary["pid"]}
    assert primary["app-id"] != secondary["app-id"], (primary, secondary)
    own_point = {"x": 300, "y": 213}
    other_point = {"x": 1100, "y": 213}

    def text(path):
        return json.loads(path.read_text())["text"]

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action, target=None):
        return call("act", body=act_request(frame, action, target))

    def click(point):
        return {"type": "click", "button": "left", **point}

    def focus(frame, target):
        return call("toplevel", "focus", "--id", str(target["id"]), "--pid", str(target["pid"]),
                    "--session-id", frame["session_id"])

    assert ipc("window-rules/focus-view", {"id": allowed["id"]})["result"] == "ok"
    native_focus = ipc("computer-use/input-targets", {"kind": "keyboard"})
    assert native_focus["targets"] == [allowed["id"]], native_focus
    initial = call("start", "--output", output, "--allow-window", f'{allowed["id"]}:{allowed["pid"]}')
    assert initial["status"] == "ready" and initial["scope"]["windows"] == [allowed], initial
    try:
        rejected_focus = focus(initial, denied)
        assert rejected_focus["code"] == "TARGET_OUTSIDE_SCOPE" and not rejected_focus["action_executed"], rejected_focus
        rejected_click = act(initial, click(other_point))
        assert rejected_click["code"] == "TARGET_OUTSIDE_SCOPE" and not rejected_click["action_executed"], rejected_click
        cross = act(initial, {"type": "drag", "path": [own_point, other_point]})
        assert cross["code"] == "SCOPE_POINTER_TARGET_UNVERIFIED" and not cross["action_executed"], cross
        unknown = act(initial, click({"x": 1850, "y": 980}))
        assert unknown["code"] == "SCOPE_POINTER_TARGET_UNVERIFIED" and not unknown["action_executed"], unknown
        frame = act(initial, click(own_point))
        assert frame["status"] == "ok", frame
        frame = act(frame, {"type": "type", "text": "scoped"})
        assert frame["status"] == "ok" and text(primary_fixture) == "scoped", frame
        sequence = {"type": "key_sequence", "steps": [{"type": "keypress", "keys": ["A"]}]}
        frame = act(frame, sequence, allowed)
        assert frame["status"] == "ok" and frame["steps_completed"] == 1, frame
        assert ipc("window-rules/focus-view", {"id": denied["id"]})["result"] == "ok"
        denied_key = act(frame, {"type": "keypress", "keys": ["A"]})
        assert denied_key["code"] == "SCOPE_INPUT_TARGET_CHANGED" and not denied_key["action_executed"], denied_key
        assert text(other_fixture) == "" and text(primary_fixture) == "scopeda"
        assert call("status")["observation_id"] is None
        recovered = focus(frame, allowed)
        assert recovered["status"] == "focused", recovered
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            ready, _ = await tool("wayfire_start", {"output": output, "allow_app_id": [primary["app-id"]]})
            ready, _ = image_call(ready)
            assert ready["scope"]["app_ids"] == [primary["app-id"]]
            try:
                await tool("wayfire_toplevel_focus", denied)
            except RuntimeError as error:
                assert "TARGET_OUTSIDE_SCOPE" in str(error)
            else:
                raise AssertionError("Unscoped focus should be refused")
            await tool("wayfire_toplevel_focus", allowed)
            await tool("wayfire_act", {"action": click(own_point)})
            response, _ = await tool("wayfire_act", {"action": {"type": "type", "text": "mcp"}})
            frame, _ = image_call(response)
            assert text(primary_fixture) == "scopedamcp" and text(other_fixture) == ""
            await tool("wayfire_stop")
            return frame

    mcp_result = asyncio.run(mcp_case())
    (root / "scope.json").write_text(json.dumps({
        "rejected_focus": rejected_focus, "rejected_pointer": rejected_click,
        "cross_window_drag": cross, "unverified_pointer": unknown,
        "rejected_keyboard": denied_key, "permitted_sequence": frame,
        "verified_focus": recovered, "mcp_app_scope": mcp_result,
    }, indent=2) + "\n")
