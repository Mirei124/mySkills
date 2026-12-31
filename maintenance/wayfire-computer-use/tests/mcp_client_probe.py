"""Run the official stdio client inside the private desktop harness."""
import asyncio
import base64
import json
import os
import signal
import sys
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def main():
    binary, output = sys.argv[1:]
    adapter = Path(binary).parents[2] / "mcp_server.py"
    params = StdioServerParameters(command=sys.executable, args=[str(adapter), "--binary", binary],
                                   env=dict(os.environ))
    async with stdio_client(params) as (reader, writer), ClientSession(reader, writer) as client:
        await client.initialize()
        listing = await client.list_tools()
        assert {tool.name for tool in listing.tools} == {
            "wayfire_start", "wayfire_act", "wayfire_stop", "wayfire_observe", "wayfire_ui_find", "wayfire_ui_tree",
            "wayfire_toplevel_list", "wayfire_toplevel_wait", "wayfire_toplevel_focus", "wayfire_ui_wait",
            "wayfire_pause", "wayfire_resume",
            "wayfire_doctor", "wayfire_status", "wayfire_capabilities", "wayfire_release_all", "wayfire_text_preflight",
        }

        act_schema = next(tool.inputSchema for tool in listing.tools if tool.name == "wayfire_act")
        assert {"Click", "TypeText", "WaitStable"}.issubset(act_schema["$defs"]), act_schema
        diagnostic = await client.call_tool("wayfire_doctor", {})
        assert diagnostic.structuredContent["sends_input"] is False
        detached_release = await client.call_tool("wayfire_release_all", {})
        assert detached_release.isError and "NO_ATTACHED_SESSION" in detached_release.content[0].text

        async def image_call(name, arguments):
            result = await client.call_tool(name, arguments)
            assert not result.isError, result.content[0]
            metadata, image = result.content
            frame = json.loads(metadata.text)
            assert image.mimeType == "image/png"
            data = base64.b64decode(image.data, validate=True)
            assert data.startswith(b"\x89PNG\r\n\x1a\n")
            assert data == Path(frame["screenshot_path"]).read_bytes()
            return frame

        first = await image_call("wayfire_start", {"output": output, "auto_select_output": True})
        status = await client.call_tool("wayfire_status", {})
        capabilities = await client.call_tool("wayfire_capabilities", {})
        assert status.structuredContent["session_id"] == first["session_id"]
        assert "click" in capabilities.structuredContent["capabilities"]["actions"]
        released = await client.call_tool("wayfire_release_all", {})
        assert released.structuredContent["status"] == "released"
        bad_action = await client.call_tool("wayfire_act", {"action": {"type": "click", "x": True, "y": 5, "button": "left"}})
        assert bad_action.isError, bad_action.content
        assert (await client.call_tool("wayfire_status", {})).structuredContent["observation_id"] == first["observation_id"]

        root = Path(os.environ["XDG_RUNTIME_DIR"])
        primary_title = json.loads((root / "fixture-state.json").read_text())["title"]
        secondary_title = json.loads((root / "guard-state.json").read_text())["title"]
        listing = await client.call_tool("wayfire_toplevel_list", {})
        assert not listing.isError, listing.content
        windows = listing.structuredContent["toplevels"]
        primary = next(view for view in windows if view["title"] == primary_title)
        secondary = next(view for view in windows if view["title"] == secondary_title)
        primary_target = {"id": primary["id"], "pid": primary["pid"]}
        secondary_target = {"id": secondary["id"], "pid": secondary["pid"]}
        assert primary["output_name"] == output and secondary["output_name"] != output
        waited = await client.call_tool("wayfire_toplevel_wait", {
            "title_regex": f"^{primary_title}$", "state": "mapped", "timeout": 5,
        })
        assert waited.structuredContent["toplevel"]["id"] == primary["id"], waited.content
        if os.environ.get("WF_UI_TEST"):
            found = await client.call_tool("wayfire_ui_find", {"role":"button", "name":"Verify location"})
            assert not found.isError, found.content
            match = found.structuredContent
            tree = await client.call_tool("wayfire_ui_tree", {"window_id":match["window_id"]})
            assert match["nodes"][0] in tree.structuredContent["nodes"]
            center = match["nodes"][0]["center"]
            await image_call("wayfire_act", {"action":{"type":"click","button":"left",**center}})
            ready_control = await image_call("wayfire_ui_wait", {
                "name": "Verify location", "window_id": primary["id"], "pid": primary["pid"],
                "timeout_ms": 5000,
            })
            assert ready_control["control"]["name"] == "Verify location" and ready_control["sends_input"] is False
            events=json.loads((Path(os.environ["XDG_RUNTIME_DIR"])/"fixture-state.json").read_text())["events"]
            assert any(event["type"]=="located-button-clicked" for event in events)
        second = await image_call("wayfire_act", {"action": {"type": "wait", "duration_ms": 5}})
        assert second["session_id"] == first["session_id"]
        assert second["observation_id"] != first["observation_id"]

        wrong_owner = await asyncio.create_subprocess_exec(
            binary, "act", stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
        rejected, _ = await wrong_owner.communicate(b'{"command":"stop","session_id":"obsolete"}')
        assert json.loads(rejected)["code"] == "UNKNOWN_SESSION"

        async with stdio_client(params) as (r2, w2), ClientSession(r2, w2) as other:
            await other.initialize()
            attached = await other.call_tool("wayfire_start", {"output": output})
            assert not attached.isError, attached.content[0]
            attached_frame = json.loads(attached.content[0].text)
            assert attached_frame["session_id"] == first["session_id"]
            stale = await client.call_tool("wayfire_act", {"action": {"type": "click", "x": 1, "y": 1, "button": "left"}})
            assert stale.isError and "STALE_OBSERVATION" in stale.content[0].text

            wrong = await other.call_tool("wayfire_toplevel_focus", secondary_target)
            assert wrong.isError and "TOPLEVEL_OUTPUT_MISMATCH" in wrong.content[0].text, wrong
            preserved = await other.call_tool("wayfire_act", {"action": {"type": "wait", "duration_ms": 1}})
            assert not preserved.isError, preserved.content

            focused = await image_call("wayfire_toplevel_focus", primary_target)
            assert focused["focus_confirmed"] and focused["focused_target"] == primary_target, focused
            assert focused["observation_id"] != attached_frame["observation_id"]
            stale = await other.call_tool("wayfire_act", {"action": {"type": "wait", "duration_ms": 1}})
            assert stale.isError and "STALE_OBSERVATION" in stale.content[0].text, stale

            capture_backend = int(os.environ["WF_TEST_PORTAL_WLR_PID"])
            os.kill(capture_backend, signal.SIGSTOP)
            try:
                await asyncio.sleep(.2)
                uncertain = await other.call_tool("wayfire_toplevel_focus", primary_target)
                assert uncertain.isError and "CAPTURE_TIMEOUT" in uncertain.content[0].text, uncertain.content[0].text
                assert '"focus_request_may_have_executed": true' in uncertain.content[0].text
            finally:
                os.kill(capture_backend, signal.SIGCONT)
            own_stale = await other.call_tool("wayfire_act", {"action": {"type": "wait", "duration_ms": 1}})
            assert own_stale.isError and "OBSERVATION_REQUIRED" in own_stale.content[0].text
            stale = await client.call_tool("wayfire_act", {"action": {"type": "wait", "duration_ms": 1}})
            assert stale.isError and "STALE_OBSERVATION" in stale.content[0].text
            (root / "mcp-window-report.json").write_text(json.dumps({
                "focused": focused, "wrong_output": wrong.content[0].text,
                "uncertain": uncertain.content[0].text, "stale": stale.content[0].text,
            }, indent=2))
            await image_call("wayfire_observe", {})
            scene = await image_call("wayfire_act", {"action": {"type": "click", "x": 300, "y": 213, "button": "left"}})
            pin = {key: scene[key] for key in ("session_id", "observation_id")}
            pin["request_id"] = "two-client-lost-reply"
            action = {"type": "type", "text": "dedup"}
            fixture = root / "fixture-state.json"
            before = json.loads(fixture.read_text())["text"]
            # Discard the initial reply after dispatch. Both MCP clients must
            # receive the same saved result without repeating the side effect.
            lost = await asyncio.create_subprocess_exec(
                binary, "act", stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.DEVNULL,
            )
            await lost.communicate(json.dumps({**pin, "action": action}).encode())
            assert lost.returncode == 0
            first_replay = await image_call("wayfire_act", {"action": action, "pin": pin})
            other_replay = await other.call_tool("wayfire_act", {"action": action, "pin": pin})
            assert not other_replay.isError, other_replay.content[0]
            assert json.loads(other_replay.content[0].text) == first_replay
            assert first_replay["observation_current"] is True
            assert json.loads(fixture.read_text())["text"] == before + "dedup"
            await image_call("wayfire_observe", {})
            replayed = await other.call_tool("wayfire_act", {"action": action, "pin": pin})
            assert json.loads(replayed.content[0].text)["observation_current"] is False
            conflict = await other.call_tool("wayfire_act", {"action": {**action, "text": "changed"}, "pin": pin})
            assert conflict.isError and "REQUEST_ID_CONFLICT" in conflict.content[0].text
            unknown = await client.call_tool("wayfire_act", {"action": action, "pin": {**pin, "session_id": "obsolete"}})
            assert unknown.isError and "UNKNOWN_SESSION" in unknown.content[0].text
            assert json.loads(fixture.read_text())["text"] == before + "dedup"
            (root / "mcp-replay.json").write_text(json.dumps({
                "replayed": first_replay,
                "historical": json.loads(replayed.content[0].text),
                "conflict": conflict.content[0].text,
                "obsolete_session": unknown.content[0].text,
                "text": json.loads(fixture.read_text())["text"],
                "actions_in_schema": sorted(act_schema["$defs"]),
            }, indent=2) + "\n")
        await image_call("wayfire_observe", {})
        await image_call("wayfire_act", {"action": {"type":"click","x":300,"y":213,"button":"left"}})
        await image_call("wayfire_act", {"action": {"type":"type","text":"MCP input"}, "target": primary_target})
        fixture = Path(os.environ["XDG_RUNTIME_DIR"]) / "fixture-state.json"
        assert json.loads(fixture.read_text())["text"].endswith("MCP input")
        before=json.loads(fixture.read_text())["text"]
        pending=asyncio.create_task(client.call_tool("wayfire_act", {"action":{"type":"type","text":"aA"*100}}))
        for _ in range(80):
            if json.loads(fixture.read_text())["text"] != before:
                break
            await asyncio.sleep(.05)
        else:
            raise AssertionError("MCP input did not begin")
        waiting = asyncio.create_task(client.call_tool("wayfire_toplevel_wait", {
            "app_id": "absent.example", "timeout": 30,
        }))
        await asyncio.sleep(.1)
        stopped = await client.call_tool("wayfire_stop", {})
        cancelled_wait = await asyncio.wait_for(waiting, 5)
        assert cancelled_wait.isError and "ACTION_CANCELLED" in cancelled_wait.content[0].text, cancelled_wait
        interrupted=await asyncio.wait_for(pending,5)
        assert interrupted.isError and "ACTION_CANCELLED" in interrupted.content[0].text,interrupted.content
        partial=json.loads(fixture.read_text())["text"]
        await asyncio.sleep(.25)
        assert len(before)<len(partial)<len(before)+200 and json.loads(fixture.read_text())["text"]==partial

        assert not stopped.isError and not Path(first["screenshot_path"]).exists()


    async with stdio_client(params) as (reader, writer), ClientSession(reader, writer) as client:
        await client.initialize()
        created=await client.call_tool("wayfire_start", {"output":output,"auto_select_output":True})
        assert not created.isError,created.content[0]
        image_path=Path(json.loads(created.content[0].text)["screenshot_path"])
        assert image_path.exists()
    for _ in range(100):
        if not image_path.exists() and not (image_path.parent/"socket").exists():
            break
        await asyncio.sleep(.05)
    else:
        raise AssertionError("Graceful MCP disconnect did not clean up the created owner")


    # Kill only the dedicated adapter, then observe the independent owner's idle cleanup.
    server = await asyncio.create_subprocess_exec(
        sys.executable, str(adapter), "--binary", binary, stdin=asyncio.subprocess.PIPE,
        stdout=asyncio.subprocess.PIPE, limit=32*1024*1024)
    async def request(method, args, number=None):
        message={"jsonrpc":"2.0","method":method,"params":args}
        if number is not None:
            message["id"]=number
        server.stdin.write(json.dumps(message).encode()+b"\n")
        await server.stdin.drain()
        if number is not None:
            reply=json.loads(await asyncio.wait_for(server.stdout.readline(),75))
            assert reply["id"]==number and "error" not in reply,reply.get("error")
            return reply["result"]
    try:
        await request("initialize",{"protocolVersion":"2025-06-18","capabilities":{},
                      "clientInfo":{"name":"abrupt-disconnect-probe","version":"1"}},1)
        await request("notifications/initialized",{})
        started=await request("tools/call",{"name":"wayfire_start","arguments":{
            "output":output,"auto_select_output":True,"idle_timeout":3}},2)
        assert not started.get("isError"),started["content"][0]
        metadata=json.loads(started["content"][0]["text"])
        image_path=Path(metadata["screenshot_path"])
        assert image_path.exists()
    finally:
        if server.returncode is None:
            server.kill()
        await server.wait()
    status=await asyncio.create_subprocess_exec(binary,"status",stdout=asyncio.subprocess.PIPE)
    active=json.loads((await status.communicate())[0])
    assert active.get("session_id")==metadata["session_id"] and active["status"]=="active",active
    for _ in range(120):
        if not image_path.exists() and not (image_path.parent/"socket").exists():
            break
        await asyncio.sleep(.05)
    else:
        raise AssertionError("Owner did not expire after abrupt MCP disconnect")


if __name__ == "__main__":
    asyncio.run(main())
