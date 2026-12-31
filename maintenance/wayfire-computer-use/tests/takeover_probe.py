"""Test optional takeover source classification and interruption in isolation."""

import asyncio
import json
from pathlib import Path
import subprocess
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli, finish, start_call


def build_test_plugin(skill, root):
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "wayfire"], text=True).split()
    subprocess.run(["c++", "-std=c++20", "-fPIC", "-shared", "-DWF_TAKEOVER_TEST", "-I", str(Path(__file__).resolve().parent),
                    str(skill / "takeover/input-activity.cpp"),
                    "-o", str(root / "libcomputer_use_input_activity.so"), *flags], check=True)


def exercise_takeover(root, env, binary, output, ipc):
    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    def source_activity():
        return ipc("computer-use/input-activity")

    def pause_for(source, reason):
        asserted = ipc("computer-use/test-input-activity", {"source": source})
        assert asserted["result"] == "ok", asserted
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            status = call("status")
            if status.get("status") == "paused":
                assert status["pause_reason"] == reason and status["observation_id"] is None, status
                return status
            time.sleep(.03)
        raise AssertionError(call("status"))

    args = ("start", "--output", output, "--auto-select-output", "--pause-on-physical-input")
    report_path = root / "takeover.json"
    diagnostic = call("doctor")
    if env["WF_TAKEOVER_TEST"] == "unavailable":
        assert diagnostic["input_activity_supported"] is False, diagnostic
        before = (root / "notifications.log").read_text()
        failed = call(*args)
        assert failed["code"].startswith("INPUT_ACTIVITY_UNAVAILABLE"), failed
        assert (root / "notifications.log").read_text() == before
        report_path.write_text(json.dumps({"unsupported_start": failed}, indent=2) + "\n")
        return
    assert diagnostic["input_activity_supported"] is True, diagnostic
    fixture = root / "fixture-state.json"

    def text():
        return json.loads(fixture.read_text())["text"]

    first = call(*args)
    assert first["status"] == "ready" and first["pause_on_physical_input"] is True, first
    try:
        before = source_activity()
        frame = act(first, {"type": "click", "button": "left", "x": 300, "y": 213})
        assert frame["status"] == "ok", frame
        frame = act(frame, {"type": "type", "text": "synthetic"})
        assert frame["status"] == "ok" and text() == "synthetic", frame
        time.sleep(.25)
        synthetic = source_activity()
        assert synthetic["synthetic"] > before["synthetic"], (before, synthetic)
        assert synthetic["physical"] == before["physical"] and synthetic["unverified"] == before["unverified"]
        assert call("status")["status"] == "active"
        waiting = start_call(binary, env, "act", body=act_request(frame, {"type": "type", "text": "A" * 100}))
        deadline = time.monotonic() + 3
        while text() == "synthetic" and time.monotonic() < deadline:
            time.sleep(.02)
        assert text().startswith("syntheticA")
        paused = pause_for("physical", "physical input")
        interrupted = finish(waiting)
        assert interrupted["code"] == "ACTION_PAUSED" and interrupted["action_executed"] is True, interrupted
        partial = text()
        time.sleep(.2)
        assert text() == partial and len(partial) < 109
        resumed = call("resume")
        assert resumed["status"] == "ok" and resumed["session_id"] == first["session_id"], resumed
        unknown = pause_for("unknown", "unverified input")
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            ready, _ = await tool("wayfire_start", {
                "output": output, "auto_select_output": True, "pause_on_physical_input": True,
            })
            ready, _ = image_call(ready)
            assert ready["pause_on_physical_input"] is True
            pause_for("physical", "physical input")
            resumed, _ = await tool("wayfire_resume")
            frame, _ = image_call(resumed)
            assert frame["session_id"] == ready["session_id"]
            await tool("wayfire_stop")
            return frame

    mcp_frame = asyncio.run(mcp_case())
    report_path.write_text(json.dumps({
        "virtual_events_before": before, "virtual_events_after": synthetic,
        "simulated_physical_pause": paused, "classified_unknown_pause": unknown,
        "interruption": interrupted, "partial": partial, "mcp_resume": mcp_frame,
        "hardware_tested": False,
    }, indent=2) + "\n")
