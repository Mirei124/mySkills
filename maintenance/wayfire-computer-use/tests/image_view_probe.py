"""Verify crop metadata, PNG dimensions and remapped clicks in the GTK fixture."""

import asyncio
import json
from pathlib import Path
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli


def dimensions(png):
    assert png.startswith(b"\x89PNG\r\n\x1a\n") and png[12:16] == b"IHDR"
    return int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")


def observe(**view):
    return {"type": "observe_view", "view": view}


def exercise_views(root, env, binary, output, view, ipc):
    fixture = root / "fixture-state.json"
    window = {"id": view["id"], "pid": view["pid"]}

    def hits():
        return sum(event["type"] == "located-button-clicked"
                   for event in json.loads(fixture.read_text())["events"])

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    def move_window(x):
        result = ipc("window-rules/configure-view", {
            "id": view["id"], "output_id": view["output-id"],
            "geometry": {"x": x, "y": 100, "width": 700, "height": 400},
            "tiled-edges": 0, "fullscreen": False,
        })
        assert result["result"] == "ok", result

    initial = call("start", "--output", output, "--auto-select-output")
    assert initial["status"] == "ready", initial
    try:
        located = call("ui", "find", "--window-id", str(view["id"]), "--role", "button", "--name", "Verify location")
        center = located["nodes"][0]["center"]
        crop = {"x": center["x"] - 80, "y": center["y"] - 20, "width": 160, "height": 40}
        frame = act(initial, observe(region=crop, max_width=80))
        assert frame["status"] == "ok" and frame["action_executed"] is False, frame
        assert dimensions(Path(frame["screenshot_path"]).read_bytes()) == (80, 20)
        assert frame["image_view"] == {
            "crop": crop, "original_width": 1920, "original_height": 1080,
            "scale_x": .5, "scale_y": .5, "window": None,
        }, frame
        before = hits()
        outside = act(frame, {"type": "click", "button": "left", "x": 80, "y": 10})
        assert outside["code"] == "COORDINATE_OUT_OF_BOUNDS" and outside["action_executed"] is False, outside
        clicked = act(frame, {"type": "click", "button": "left", "x": 40, "y": 10})
        assert clicked["status"] == "ok" and hits() == before + 1, clicked
        assert dimensions(Path(clicked["screenshot_path"]).read_bytes()) == (1920, 1080)
        assert "image_view" not in clicked, clicked
        invalid = act(clicked, observe(region={"x": 1910, "y": 0, "width": 20, "height": 20}))
        assert invalid["code"] == "REGION_OUT_OF_BOUNDS", invalid
        cropped = act(clicked, observe(window=window, max_width=350))
        assert cropped["status"] == "ok" and cropped["image_view"]["window"] == window, cropped
        assert cropped["width"] == 350 and cropped["image_view"]["crop"]["x"] > 0, cropped
        assert dimensions(Path(cropped["screenshot_path"]).read_bytes()) == (cropped["width"], cropped["height"])
        move_window(200)
        time.sleep(.2)
        stale = act(cropped, {"type": "click", "button": "left", "x": 100, "y": 100})
        assert stale["code"].startswith("IMAGE_VIEW_WINDOW_CHANGED") and stale["action_executed"] is False, stale
        assert call("status")["observation_id"] is None and hits() == before + 1
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    move_window(100)
    time.sleep(.2)

    async def mcp_case():
        async with mcp(binary, env) as tool:
            await tool("wayfire_start", {"output": output, "auto_select_output": True})
            response, _ = await tool("wayfire_act", {"action": observe(region=crop, max_height=20)})
            image, data = image_call(response)
            assert dimensions(data) == (80, 20) and image["image_view"]["crop"] == crop, image
            await tool("wayfire_act", {"action": {"type": "click", "button": "left", "x": 40, "y": 10}})
            assert hits() == before + 2
            await tool("wayfire_stop")
            return image

    mcp_view = asyncio.run(mcp_case())
    (root / "image-view.json").write_text(json.dumps({
        "cli_region": frame, "window_crop": cropped, "mcp_region": mcp_view,
        "click_returned_full_image": clicked,
        "invalid_coordinate": outside, "invalid_region": invalid, "window_changed": stale,
        "verified_button_hits": hits(),
    }, indent=2) + "\n")
