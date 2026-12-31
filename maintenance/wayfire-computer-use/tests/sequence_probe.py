"""Verify constrained keyboard sequences on two private GTK windows."""

import asyncio
import json
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli, finish, start_call


def keys(*names):
    return {"type": "keypress", "keys": list(names)}


def sequence(*steps):
    return {"type": "key_sequence", "steps": steps}


def exercise_sequence(root, env, binary, output, ipc, primary, secondary):
    primary_state = root / "fixture-state.json"
    secondary_state = root / "guard-state.json"
    target = {"id": primary["id"], "pid": primary["pid"]}

    def text(path):
        return json.loads(path.read_text())["text"]

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action, guard=None):
        return call("act", body=act_request(frame, action, guard))

    entry_click = {"type": "click", "button": "left", "x": 300, "y": 213}
    initial = call("start", "--output", output, "--auto-select-output")
    assert initial["status"] == "ready", initial
    try:
        frame = act(initial, entry_click)
        frame = act(frame, {"type": "type", "text": "replace"})
        missing = act(frame, sequence(keys("A")))
        assert missing["code"] == "SEQUENCE_TARGET_REQUIRED" and missing["action_executed"] is False, missing
        request = act_request(frame, sequence(keys("CTRL", "A"), keys("B")), target)
        successful = call("act", body=request)
        assert successful["status"] == "ok" and successful["steps_completed"] == 2, successful
        assert successful["action_executed"] is True and text(primary_state) == "b"
        assert call("act", body=request) == successful and text(primary_state) == "b"
        refused = {}
        for chord in (("ALT", "F4"), ("ENTER",), ("DELETE",), ("CTRL", "W"), ("CTRL", "Q"),
                      ("CTRL", "V"), ("CTRL", "C"), ("CTRL", "S")):
            result = act(successful, sequence(keys("C"), keys(*chord)), target)
            assert result["code"] == "UNSAFE_SEQUENCE_CHORD" and not result["action_executed"], result
            assert text(primary_state) == "b"
            refused["+".join(chord)] = result

        running = start_call(binary, env, "act", body=act_request(successful,
            sequence(keys("C"), {"type": "wait", "duration_ms": 1000}, keys("D")), target))
        deadline = time.monotonic() + 3
        while text(primary_state) == "b" and time.monotonic() < deadline:
            time.sleep(.02)
        assert text(primary_state) == "bc"
        time.sleep(.16)
        assert ipc("window-rules/focus-view", {"id": secondary["id"]})["result"] == "ok"
        interrupted = finish(running)
        assert interrupted["code"].startswith("FOCUS_GUARD") and interrupted["action_executed"] is True, interrupted
        assert interrupted["steps_completed"] == 1 and text(primary_state) == "bc" and text(secondary_state) == ""
        invalidated = act(successful, keys("D"), target)
        assert invalidated["code"] == "STALE_OBSERVATION", invalidated
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            await tool("wayfire_start", {"output": output, "auto_select_output": True})
            await tool("wayfire_toplevel_focus", target)
            await tool("wayfire_act", {"action": entry_click})
            result, _ = await tool("wayfire_act", {
                "action": sequence(keys("CTRL", "A"), keys("E")), "target": target,
            })
            after, _ = image_call(result)
            assert after["steps_completed"] == 2 and after["action_executed"] is True and text(primary_state) == "e"
            await tool("wayfire_stop")
            return after

    mcp_after = asyncio.run(mcp_case())
    (root / "sequence.json").write_text(json.dumps({
        "missing_target": missing, "successful": successful, "unsafe_refused": refused,
        "interrupted": interrupted, "invalidated": invalidated, "mcp": mcp_after,
    }, indent=2) + "\n")
