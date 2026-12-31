"""Verify opt-in image retention preserves replay deduplication and cleanup."""

import asyncio
import json
from pathlib import Path

from observation_benchmark import image_call, mcp, storage
from ticket_probes import act_request, cli


def exercise_retention(root, env, binary, output):
    fixture = root / "fixture-state.json"

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    initial = call("start", "--output", output, "--auto-select-output", "--image-retention", "2")
    assert initial["status"] == "ready" and initial["image_retention"] == 2, initial
    try:
        different = call("start", "--output", output, "--image-retention", "3")
        assert different["code"] == "ACTIVE_RETENTION_MISMATCH", different
        click = {"type": "click", "button": "left", "x": 300, "y": 213}
        frame = call("act", body=act_request(initial, click))
        side_effect = act_request(frame, {"type": "type", "text": "x"})
        result = call("act", body=side_effect)
        assert result["status"] == "ok" and result["action_executed"] is True
        assert storage(frame)["png_count"] == 2
        assert call("act", body=side_effect) == result
        previous = result
        for _ in range(8):
            frame = call("act", body=act_request(previous, {"type": "screenshot"}))
            assert frame["status"] == "ok", frame
            assert storage(frame)["png_count"] == 2
            assert Path(previous["screenshot_path"]).exists()
            previous = frame
        result_storage = storage(frame)
        expired = call("act", body=side_effect)
        assert expired["code"] == "REPLAY_IMAGE_EXPIRED" and expired["action_executed"] is True, expired
        assert json.loads(fixture.read_text())["text"] == "x"
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}
    assert storage(initial) == {"png_count": 0, "png_bytes": 0}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            ready, _ = await tool("wayfire_start", {
                "output": output, "auto_select_output": True, "image_retention": 1,
            })
            ready, _ = image_call(ready)
            assert ready["image_retention"] == 1, ready
            response, _ = await tool("wayfire_observe")
            latest, _ = image_call(response)
            assert storage(latest)["png_count"] == 1
            assert not Path(ready["screenshot_path"]).exists()
            await tool("wayfire_stop")
            assert storage(latest)["png_count"] == 0
            return latest

    latest = asyncio.run(mcp_case())
    (root / "image-retention.json").write_text(json.dumps({
        "retained_cli": result_storage, "conflicting_attach": different,
        "expired_side_effect": expired, "typed_text": "x", "mcp_observation": latest,
        "after_stop": storage(initial),
    }, indent=2) + "\n")
