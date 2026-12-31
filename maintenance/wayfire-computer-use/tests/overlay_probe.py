"""Verify real layer rendering, pointer pass-through and read-only guidance."""

import asyncio
import json
from pathlib import Path

import gi

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf


ACTIVE = (21, 127, 101)
GUIDE = (18, 104, 165)
TARGET = (255, 219, 80)
REGION = {"x": 160, "y": 160, "width": 210, "height": 100}
CLICK = {"type": "click", "button": "left", "x": 300, "y": 213}


def pixel(frame, x, y):
    data = GdkPixbuf.Pixbuf.new_from_file(frame["screenshot_path"])
    offset = y * data.get_rowstride() + x * data.get_n_channels()
    return tuple(data.get_pixels()[offset:offset + 3])


def private_workers(root, binary):
    identity = binary.encode(), b"worker"
    environment = f"XDG_RUNTIME_DIR={root}".encode()
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            command = (entry / "cmdline").read_bytes().split(b"\0")
            environ = (entry / "environ").read_bytes().split(b"\0")
            if tuple(command[:2]) == identity and environment in environ:
                yield int(entry.name)
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            continue


def exercise_overlay(root, env, binary, output, view):
    fixture = root / "fixture-state.json"
    target = {"id": view["id"], "pid": view["pid"]}

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action, keyboard_target=None):
        return call("act", body=act_request(frame, action, keyboard_target))

    def require_pixel(frame, x, y, rgb):
        actual = pixel(frame, x, y)
        assert actual == rgb, (x, y, actual, rgb, frame)

    initial = call("start", "--output", output, "--overlay")
    assert initial["status"] == "ready" and initial["overlay"] is True, initial
    try:
        require_pixel(initial, 14, 14, ACTIVE)
        guide = act(initial, {"type": "guide", "region": REGION})
        assert guide["status"] == "ok" and guide["action_executed"] is False, guide
        require_pixel(guide, 14, 14, GUIDE)
        require_pixel(guide, REGION["x"], REGION["y"] + 10, TARGET)
        assert guide["focused_target"] == initial["focused_target"] == target
        frame = act(guide, CLICK)
        assert frame["status"] == "ok", frame
        require_pixel(frame, REGION["x"], REGION["y"] + 10, TARGET)
        received = act(frame, {"type": "type", "text": "pass-through"}, target)
        assert received["status"] == "ok" and json.loads(fixture.read_text())["text"] == "pass-through", received
        dismissed = act(received, {"type": "guide"})
        assert dismissed["status"] == "ok" and dismissed["guide"] is None, dismissed
        require_pixel(dismissed, 14, 14, ACTIVE)
        assert pixel(dismissed, REGION["x"], REGION["y"] + 10) != TARGET
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    plain = call("start", "--output", output)
    assert plain["status"] == "ready" and not plain["overlay"]
    try:
        assert pixel(plain, 14, 14) not in (ACTIVE, GUIDE)
    finally:
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            result, _ = await tool("wayfire_start", {"output": output, "overlay": True, "guidance_only": True})
            first, _ = image_call(result)
            assert first["guidance_only"] is True and list(private_workers(root, binary)) == []
            require_pixel(first, 14, 14, GUIDE)
            result, _ = await tool("wayfire_act", {"action": {"type": "guide", "region": REGION}})
            guided, _ = image_call(result)
            require_pixel(guided, REGION["x"], REGION["y"] + 10, TARGET)
            cli_rejected = act(guided, CLICK)
            assert cli_rejected["code"] == "GUIDANCE_ONLY" and cli_rejected["action_executed"] is False
            for name, arguments in (("wayfire_act", {"action": CLICK}), ("wayfire_toplevel_focus", target)):
                try:
                    await tool(name, arguments)
                except RuntimeError as error:
                    assert "GUIDANCE_ONLY" in str(error)
                else:
                    raise AssertionError("Expected guidance-only write refusal")
            assert json.loads(fixture.read_text())["text"] == "pass-through"
            await tool("wayfire_pause")
            resumed, _ = await tool("wayfire_resume")
            resumed, _ = image_call(resumed)
            assert list(private_workers(root, binary)) == []
            require_pixel(resumed, 14, 14, GUIDE)
            await tool("wayfire_stop")
            return guided, cli_rejected

    mcp_frame, refused = asyncio.run(mcp_case())
    (root / "overlay.json").write_text(json.dumps({
        "active": initial, "guide": guide, "click_through": received, "dismissed": dismissed,
        "headless_default": plain, "mcp_guidance": mcp_frame, "guidance_write_refused": refused,
        "captured_overlay_pixels_verified": True, "guidance_worker_count": 0,
    }, indent=2) + "\n")
