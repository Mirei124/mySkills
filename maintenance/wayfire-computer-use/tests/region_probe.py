"""Verify regional pixel stability against fresh private Wayfire frames."""

import asyncio
import json
import os
import signal
import subprocess
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli, finish, start_call


STILL = {"x": 1700, "y": 850, "width": 100, "height": 100}
MOVING = {"x": 100, "y": 100, "width": 700, "height": 475}


def stable(region, frames=4):
    return {"type": "wait_stable", "frames": frames, "region": region}


def exercise_regions(root, env, binary, output):
    async def mcp_case():
        async with mcp(binary, env) as tool:
            initial, _ = await tool("wayfire_start", {"output": output, "auto_select_output": True})
            initial, _ = image_call(initial)
            waiting, _ = await tool("wayfire_act", {"action": stable(STILL)})
            after, pixels = image_call(waiting)
            assert after["observation_id"] != initial["observation_id"] and after["action_executed"] is False
            assert (after["width"], after["height"]) == (1920, 1080)
            assert pixels.startswith(b"\x89PNG")
            await tool("wayfire_stop")
            return after

    mcp_frame = asyncio.run(mcp_case())

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def action(frame, action):
        return call("act", body=act_request(frame, action))

    def owner():
        frame = call("start", "--output", output, "--auto-select-output")
        assert frame["status"] == "ready", frame
        return frame

    initial = owner()
    try:
        frame = action(initial, stable(STILL))
        assert frame["status"] == "ok" and frame["action_executed"] is False, frame
        assert frame["observation_id"] != initial["observation_id"] and frame["width"] == 1920
        stale = action(initial, stable(STILL))
        assert stale["code"] == "STALE_OBSERVATION", stale
        empty = action(frame, stable({**STILL, "width": 0}))
        assert empty["code"] == "EMPTY_REGION", empty
        invalid = action(frame, stable({**STILL, "width": 250}))
        assert invalid["code"] == "REGION_OUT_OF_BOUNDS", invalid
        moving = action(frame, stable(MOVING, 60))
        assert moving["code"] == "CAPTURE_TIMEOUT", moving

        backend = int(env["WF_TEST_PORTAL_WLR_PID"])
        os.kill(backend, signal.SIGSTOP)
        try:
            time.sleep(.15)
            stalled = action(frame, stable(STILL))
            assert stalled["code"] == "CAPTURE_TIMEOUT", stalled
            pending = start_call(binary, env, "act", body=act_request(frame, stable(STILL)))
            time.sleep(.3)
            stop = start_call(binary, env, "stop")
            cancelled = finish(pending)
            assert cancelled["code"] == "ACTION_CANCELLED" and cancelled["action_executed"] is False, cancelled
        finally:
            os.kill(backend, signal.SIGCONT)
        assert finish(stop) == {"status": "stopped", "errors": []}
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    initial = owner()
    try:
        pending = start_call(binary, env, "act", body=act_request(initial, stable(MOVING, 60)))
        time.sleep(.3)
        assert pending.poll() is None
        subprocess.run(
            ["wlr-randr", "--output", output, "--pos", "2200,0"],
            env=env, check=True, capture_output=True, timeout=5,
        )
        layout = finish(pending)
        assert layout["code"] == "LAYOUT_CHANGED" and layout["action_executed"] is False, layout
        assert call("status")["observation_id"] is None
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}
    (root / "region-stability.json").write_text(json.dumps({
        "outside_motion_cli": frame, "outside_motion_mcp": mcp_frame, "inside_motion": moving,
        "stale_observation": stale, "invalid": invalid, "empty": empty,
        "stalled": stalled, "cancelled": cancelled, "layout": layout,
    }, indent=2) + "\n")
