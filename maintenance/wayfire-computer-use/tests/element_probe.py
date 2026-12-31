"""Exercise observation-bound element references on an isolated GTK window."""

import asyncio
import json
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli


def control(frame):
    assert frame["status"] == "ok" and frame["window_focused"] is True, frame
    button = next(row for row in frame["controls"] if row["name"] == "Verify location")
    assert button["element_ref"] and button["center"], button
    return button


def click(button):
    return {"type": "click_element", "element_ref": button["element_ref"]}


def exercise_elements(root, env, binary, output, view):
    fixture = root / "fixture-state.json"
    observe = {"type": "observe_window", "window": {"id": view["id"], "pid": view["pid"]}}

    def hits():
        return sum(event["type"] == "located-button-clicked"
                   for event in json.loads(fixture.read_text())["events"])

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    initial = call("start", "--output", output, "--auto-select-output")
    assert initial["status"] == "ready", initial
    try:
        frame = act(initial, observe)
        button = control(frame)
        assert frame["observation_id"] != initial["observation_id"]
        before = hits()
        successful = act(frame, click(button))
        assert successful["status"] == "ok" and hits() == before + 1, successful
        old_context = act(frame, click(button))
        assert old_context["code"] == "STALE_OBSERVATION", old_context
        stale_ref = act(successful, click(button))
        assert stale_ref["code"] == "STALE_ELEMENT_REFERENCE", stale_ref
        for marker, code in (
            ("disabled", "ELEMENT_UNAVAILABLE"),
            ("moved", "ELEMENT_MOVED"),
            ("duplicate", "ELEMENT_AMBIGUOUS"),
        ):
            frame = act(successful, observe)
            button = control(frame)
            flag = fixture.with_suffix(f".{marker}")
            flag.touch()
            try:
                time.sleep(.2)
                rejected = act(frame, click(button))
                assert rejected["code"] == code and rejected["action_executed"] is False, rejected
                assert hits() == before + 1
                successful = frame
            finally:
                flag.unlink()
            time.sleep(.2)
        coordinate = act(successful, {"type": "click", "button": "left", **button["center"]})
        assert coordinate["status"] == "ok" and hits() == before + 2, coordinate
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            await tool("wayfire_start", {"output": output, "auto_select_output": True})
            result, _ = await tool("wayfire_act", {"action": observe})
            image, png = image_call(result)
            assert image["window"]["id"] == view["id"] and png.startswith(b"\x89PNG"), image
            button = control(image)
            result, _ = await tool("wayfire_act", {"action": click(button)})
            after, _ = image_call(result)
            assert after["action_executed"] is True and hits() == before + 3, after
            await tool("wayfire_stop")
            return after

    mcp_after = asyncio.run(mcp_case())
    (root / "element-observation.json").write_text(json.dumps({
        "stale_observation": old_context, "stale_reference": stale_ref,
        "joint_observation": frame, "verified_click": mcp_after,
        "coordinate_click": coordinate, "rejected_duplicate": rejected,
        "button_clicks": hits(),
    }, indent=2) + "\n")
