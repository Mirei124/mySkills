"""Exercise text timing guidance and authorized large clipboard delivery in isolation."""

import asyncio
import json
import subprocess
import time

from observation_benchmark import image_call, mcp
from ticket_probes import act_request, cli


CLICK = {"type": "click", "button": "left", "x": 300, "y": 213}
SELECT_ALL = {"type": "keypress", "keys": ["CTRL", "A"]}


def exercise_long_text(root, env, binary, output):
    fixture = root / "fixture-state.json"
    document = "Dépôt de contrôle " * 700 + "😀𠀀 e\u0301 中文"
    assert len(document) > 10000 and len(document.encode()) < 65536

    def call(*args, body=None):
        return cli(binary, env, *args, body=body)

    def act(frame, action):
        return call("act", body=act_request(frame, action))

    def text():
        return json.loads(fixture.read_text())["text"]

    def clipboard():
        return subprocess.check_output(["wl-paste", "--no-newline"], env=env, text=True, timeout=5)

    timing = call("text-preflight", body={"text": "a" * 350})
    assert timing["native"]["scheduled_delay_ms"] == 35000 and not timing["native"]["delay_within_deadline"]
    assert timing["recommended_mode"] == "clipboard_if_authorized" and timing["clipboard"]["requires_authorization"]
    unicode = call("text-preflight", body={"text": "😀𠀀"})
    assert unicode["native"]["failure"] == "UNSUPPORTED_NON_BMP_TEXT" and unicode["clipboard"]["eligible_payload"]
    large = call("text-preflight", body={"text": document})
    assert not large["native"]["eligible"] and large["clipboard"]["eligible_payload"]
    oversized = "z" * 32769
    size_check = call("text-preflight", body={"text": oversized})
    assert size_check["clipboard"]["failure"] == "CLIPBOARD_TEXT_TOO_LARGE"

    initial = call("start", "--output", output, "--auto-select-output")
    assert initial["status"] == "ready", initial
    seed = subprocess.Popen(["wl-copy", "--foreground", "unchanged selection"],
        env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 4
        while True:
            try:
                if clipboard() == "unchanged selection":
                    break
            except subprocess.CalledProcessError:
                pass
            assert time.monotonic() < deadline, "Clipboard seed did not appear"
            time.sleep(.02)
        frame = act(initial, CLICK)
        refused = act(frame, {"type": "type", "text": "😀𠀀"})
        assert refused["code"] == "UNSUPPORTED_NON_BMP_TEXT" and refused["action_executed"] is False, refused
        boundary = act(frame, {"type": "type", "text": oversized, "via_clipboard": True})
        assert boundary["code"] == "CLIPBOARD_TEXT_TOO_LARGE" and boundary["action_executed"] is False, boundary
        assert clipboard() == "unchanged selection" and text() == ""
        started = time.monotonic()
        frame = act(frame, {"type": "type", "text": document, "via_clipboard": True})
        elapsed = time.monotonic() - started
        assert frame["status"] == "ok" and text() == document, frame
        assert frame["action_executed"] is True
    finally:
        if seed.poll() is None:
            seed.terminate()
            seed.wait(timeout=5)
        assert call("stop") == {"status": "stopped", "errors": []}

    async def mcp_case():
        async with mcp(binary, env) as tool:
            before, _ = await tool("wayfire_text_preflight", {"text": document})
            assert before["structuredContent"]["recommended_mode"] == "clipboard_if_authorized"
            await tool("wayfire_start", {"output": output, "auto_select_output": True})
            await tool("wayfire_act", {"action": CLICK})
            await tool("wayfire_act", {"action": SELECT_ALL})
            after, _ = await tool("wayfire_act", {"action": {
                "type": "type", "text": document + " from MCP", "via_clipboard": True,
            }})
            reply, _ = image_call(after)
            assert reply["action_executed"] is True and text() == document + " from MCP", reply
            await tool("wayfire_stop")
            return reply

    mcp_result = asyncio.run(mcp_case())
    (root / "long-text.json").write_text(json.dumps({
        "native_estimate": timing, "supplementary_estimate": unicode, "large_estimate": large,
        "oversized": boundary, "unauthorized_native_paste_refused": refused,
        "clipboard_preserved": True, "verified_cli_code_points": len(document),
        "verified_cli_utf8_bytes": len(document.encode()), "verified_cli_seconds": elapsed,
        "verified_mcp_code_points": len(document + " from MCP"), "mcp_result": mcp_result,
    }, indent=2) + "\n")
