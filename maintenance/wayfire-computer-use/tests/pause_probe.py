"""Verify interruptible pause and same-owner resume on a private GTK fixture."""

import asyncio
import json
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli, finish, start_call


CLICK = {"type": "click", "button": "left", "x": 300, "y": 213}


def typing(text):
    return {"type": "type", "text": text}


def exercise_pause(root, env, binary, output):
    fixture = root / "fixture-state.json"

    def text():
        return json.loads(fixture.read_text())["text"]

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    ready = call("start", "--output", output, "--auto-select-output")
    assert ready["status"] == "ready", ready
    try:
        latest = act(ready, CLICK)
        assert latest["status"] == "ok", latest
        pending = start_call(binary, env, "act", body=act_request(latest, typing("A" * 100)))
        deadline = time.monotonic() + 5
        while not text() and time.monotonic() < deadline:
            time.sleep(.01)
        assert text()
        started = time.monotonic()
        paused = call("pause", "--session-id", ready["session_id"])
        elapsed = time.monotonic() - started
        assert paused["status"] == "paused" and paused["observation_id"] is None, paused
        assert elapsed < 2
        cancelled = finish(pending)
        assert cancelled["code"] == "ACTION_PAUSED" and cancelled["action_executed"] is True, cancelled
        partial = text()
        assert 0 < len(partial) < 100
        time.sleep(.2)
        assert text() == partial
        rejected = act(latest, typing("should not arrive"))
        assert rejected["code"] == "SESSION_PAUSED" and rejected["action_executed"] is False, rejected
        refused = call("resume", "--session-id", "s-wrong")
        assert refused["code"] == "UNKNOWN_SESSION", refused
        resumed = call("resume", "--session-id", ready["session_id"])
        assert resumed["status"] == "ok" and resumed["session_id"] == ready["session_id"], resumed
        assert resumed["observation_id"] != latest["observation_id"]
        assert call("status")["owner_pid"] == ready["owner_pid"]
        stale = act(latest, typing("stale"))
        assert stale["code"] == "STALE_OBSERVATION", stale
        normal = act(resumed, typing("ok"))
        assert normal["status"] == "ok" and text() == partial + "ok", normal
        assert call("pause")["status"] == "paused"
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            ready, _ = await tool("wayfire_start", {"output": output, "auto_select_output": True})
            ready, _ = image_call(ready)
            await tool("wayfire_act", {"action": CLICK})
            paused, _ = await tool("wayfire_pause")
            payload = paused.get("structuredContent") or json.loads(paused["content"][0]["text"])
            assert payload["status"] == "paused", paused
            resume, _ = await tool("wayfire_resume")
            frame, _ = image_call(resume)
            assert frame["session_id"] == ready["session_id"] and frame["observation_id"] != ready["observation_id"]
            before = text()
            await tool("wayfire_act", {"action": typing("mcp")})
            assert text() == before + "mcp"
            await tool("wayfire_stop")
            return frame

    mcp_resumed = asyncio.run(mcp_case())
    (root / "pause-resume.json").write_text(json.dumps({
        "pause_seconds": elapsed, "paused": paused, "interrupted": cancelled,
        "partial_input": partial, "paused_write": rejected, "wrong_session": refused,
        "stale_observation": stale, "resumed": resumed, "mcp_resumed": mcp_resumed,
        "resumed_input": partial + "ok",
    }, indent=2) + "\n")
