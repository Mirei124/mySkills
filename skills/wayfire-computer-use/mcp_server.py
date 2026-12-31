# /// script
# requires-python = ">=3.10"
# dependencies = ["mcp==1.30.0"]
# ///
"""Stdio MCP adapter for the local Wayfire owner."""
import argparse
import asyncio
import base64
import json
import os
import time
import uuid
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Literal

from mcp.server.fastmcp import FastMCP
from mcp.types import CallToolResult, ImageContent, TextContent
from pydantic import Field

from mcp_actions import Action, RequestPin, WindowTarget


class CliError(ValueError):
    def __init__(self, result):
        self.result = result
        super().__init__(json.dumps(result))


def create_server(binary: Path) -> FastMCP:
    timing_enabled = "WAYFIRE_OBSERVATION_TIMINGS" in os.environ
    session_id = None
    observation_id = None
    created = False
    stopping = False
    busy = asyncio.Lock()

    async def cli(*args, body=None):
        started = time.perf_counter_ns()
        process = await asyncio.create_subprocess_exec(
            str(binary), *args, stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE,
        )
        try:
            data = json.dumps(body, ensure_ascii=False).encode() if body is not None else b""
            output, _ = await process.communicate(data)
        finally:
            if process.returncode is None:
                try:
                    process.kill()
                except ProcessLookupError:
                    pass
                await process.wait()
        result = json.loads(output)
        if process.returncode or result.get("status") == "error":
            raise CliError(result)
        if timing_enabled and "timing_ms" in result:
            result["timing_ms"]["adapter_action_cli"] = (time.perf_counter_ns() - started) / 1e6
        return result

    async def stop_session():
        nonlocal session_id, observation_id, created, stopping
        if stopping:
            raise ValueError("STOP_IN_PROGRESS")
        if session_id is None:
            raise ValueError("NO_ATTACHED_SESSION")
        observation_id = None
        stopping = True
        try:
            result = await cli("act", body={"command": "stop", "session_id": session_id})
        finally:
            stopping = False
        session_id = observation_id = None
        created = False
        return result

    @asynccontextmanager
    async def lifespan(_server):
        try:
            yield {}
        finally:
            if created and session_id:
                await stop_session()

    server = FastMCP(
        "wayfire-computer-use",
        instructions="Inspect each returned screenshot before choosing input. Choose the output "
                     "with the user on multi-output desktops. Stop the session at completion.",
        lifespan=lifespan,
    )

    def image_result(result, *, adopt=True):
        nonlocal observation_id
        if result["session_id"] != session_id:
            raise ValueError("SESSION_CHANGED")
        started = time.perf_counter_ns()
        try:
            data = Path(result["screenshot_path"]).read_bytes()
        except FileNotFoundError as error:
            observation_id = None
            raise ValueError("OBSERVATION_IMAGE_EXPIRED") from error
        image = ImageContent(type="image", mimeType="image/png",
                             data=base64.b64encode(data).decode("ascii"))
        if timing_enabled and "timing_ms" in result:
            result["timing_ms"]["adapter_image"] = (time.perf_counter_ns() - started) / 1e6
        metadata = TextContent(type="text", text=json.dumps(result))
        observation_id = result["observation_id"] if adopt else None
        return CallToolResult(content=[metadata, image])

    async def capture():
        nonlocal observation_id
        observation_id = None
        started = time.perf_counter_ns()
        status = await cli("status")
        status_elapsed = (time.perf_counter_ns() - started) / 1e6
        if status["session_id"] != session_id:
            raise ValueError("SESSION_CHANGED")
        result = await cli("act", body={
            "session_id": session_id, "observation_id": status["observation_id"],
            "request_id": uuid.uuid4().hex, "action": {"type": "screenshot"},
        })
        if timing_enabled and "timing_ms" in result:
            result["timing_ms"]["adapter_status_cli"] = status_elapsed
        return image_result(result)

    async def session_read(command):
        result = await cli(command)
        if session_id is not None and result.get("session_id") != session_id:
            raise ValueError("SESSION_CHANGED")
        return metadata_result(result)

    @server.tool()
    async def wayfire_text_preflight(text: str = Field(max_length=65536)) -> CallToolResult:
        """Estimate native key timing and test clipboard payload limits without sending input."""
        return metadata_result(await cli("text-preflight", body={"text": text}))

    @server.tool()
    async def wayfire_doctor() -> CallToolResult:
        """Inspect Wayfire, Portal and input capabilities without starting a session."""
        return metadata_result(await cli("doctor"))

    @server.tool()
    async def wayfire_status() -> CallToolResult:
        """Read the current Wayfire owner status without attaching or modifying it."""
        return await session_read("status")

    @server.tool()
    async def wayfire_capabilities() -> CallToolResult:
        """Read the current owner's action capabilities without modifying it."""
        return await session_read("capabilities")

    @server.tool()
    async def wayfire_release_all() -> CallToolResult:
        """Ask the attached owner to release keys and buttons for recovery."""
        if stopping or not session_id:
            raise ValueError("NO_ATTACHED_SESSION")
        return metadata_result(await cli("act", body={"command": "release_all", "session_id": session_id}))

    @server.tool()
    async def wayfire_start(output: str | None = None, auto_select_output: bool = False,
                            idle_timeout: int = Field(default=300, ge=1, le=3600),
                            image_retention: int | None = Field(default=None, ge=1, le=1000),
                            pause_on_physical_input: bool = False, overlay: bool = False,
                            guidance_only: bool = False, allow_app_id: list[str] | None = None,
                            allow_window: list[WindowTarget] | None = None) -> CallToolResult:
        """Start or attach and return the first PNG. Auto-selection authorizes one selector click."""
        nonlocal session_id, observation_id, created
        if stopping or busy.locked():
            raise ValueError("ADAPTER_BUSY")
        async with busy:
            args = ["start", "--idle-timeout", str(idle_timeout)]
            if output is not None:
                args.extend(["--output", output])
            if image_retention is not None:
                args.extend(["--image-retention", str(image_retention)])
            if auto_select_output:
                args.append("--auto-select-output")
            if pause_on_physical_input:
                args.append("--pause-on-physical-input")
            if overlay:
                args.append("--overlay")
            if guidance_only:
                args.append("--guidance-only")
            for app in allow_app_id or ():
                args.append(f"--allow-app-id={app}")
            for window in allow_window or ():
                value = str(window.id) if window.pid is None else f"{window.id}:{window.pid}"
                args.extend(["--allow-window", value])
            result = await cli(*args)
            if result["status"] not in ("active", "ready"):
                raise ValueError(json.dumps(result))
            if output is not None and result.get("output") != output:
                raise ValueError("ACTIVE_OUTPUT_MISMATCH")
            created = result["status"] == "ready" or (created and session_id == result["session_id"])
            session_id = result["session_id"]
            observation_id = None
            return image_result(result) if result["status"] == "ready" else await capture()

    def metadata_result(result):
        return CallToolResult(content=[TextContent(type="text", text=json.dumps(result))],
                              structuredContent=result)

    async def ui_result(*args):
        return metadata_result(await cli("ui", *args))

    @server.tool()
    async def wayfire_ui_tree(window_id: int = Field(gt=0)) -> CallToolResult:
        """Read accessible roles, names, states and bounds in one mapped Wayfire window."""
        return await ui_result("tree", "--window-id", str(window_id))

    @server.tool()
    async def wayfire_ui_find(role: str, name: str, window_id: int | None = Field(default=None, gt=0)) -> CallToolResult:
        """Find exact accessible names in the specified or focused window. Verify the output and center against the last PNG before input."""
        args = ["find", "--role", role, "--name", name]
        if window_id is not None:
            args.extend(["--window-id", str(window_id)])
        return await ui_result(*args)

    async def window_read(*args):
        if stopping:
            raise ValueError("SESSION_STOPPING")
        if session_id is not None:
            args = (*args, "--session-id", session_id)
        return metadata_result(await cli("toplevel", *args))

    @server.tool()
    async def wayfire_toplevel_list() -> CallToolResult:
        """List mapped Wayfire windows and their IDs, PIDs and outputs."""
        return await window_read("list")

    @server.tool()
    async def wayfire_toplevel_wait(
        app_id: str | None = None, title_regex: str | None = None,
        state: Literal["focused", "mapped"] = "mapped",
        timeout: int = Field(default=10, ge=1, le=120),
    ) -> CallToolResult:
        """Wait for one mapped or focused window using an exact app ID or a title regex."""
        if (app_id is None) == (title_regex is None):
            raise ValueError("ONE_TOPLEVEL_MATCHER_REQUIRED")
        matcher = f"--app-id={app_id}" if app_id is not None else f"--title-regex={title_regex}"
        return await window_read("wait", matcher, "--state", state, "--timeout", str(timeout))

    @server.tool()
    async def wayfire_toplevel_focus(
        id: int = Field(gt=0, le=2**64 - 1, strict=True), pid: int | None = Field(default=None, gt=0, le=2**32 - 1, strict=True),
    ) -> CallToolResult:
        """Focus an identified window on the attached output and return a fresh PNG."""
        nonlocal observation_id
        if stopping or busy.locked() or not session_id:
            raise ValueError("ADAPTER_BUSY_OR_NO_SESSION")
        async with busy:
            previous = observation_id
            observation_id = None
            args = ["toplevel", "focus", "--id", str(id), "--session-id", session_id]
            if pid is not None:
                args.extend(["--pid", str(pid)])
            try:
                return image_result(await cli(*args))
            except CliError as error:
                if (not stopping and error.result.get("session_id") == session_id
                        and error.result.get("focus_request_may_have_executed") is False
                        and error.result.get("observation_id") == previous):
                    observation_id = previous
                raise

    @server.tool()
    async def wayfire_ui_wait(
        name: str = Field(min_length=1), window_id: int = Field(gt=0, le=2**64 - 1, strict=True),
        pid: int | None = Field(default=None, gt=0, le=2**32 - 1, strict=True),
        state: Literal["present", "enabled"] = "enabled",
        timeout_ms: int = Field(default=10000, ge=1, le=30000),
    ) -> CallToolResult:
        """Wait for one exact-name accessible button and return a fresh PNG."""
        if stopping or busy.locked() or not session_id:
            raise ValueError("ADAPTER_BUSY_OR_NO_SESSION")
        async with busy:
            args = ["ui", "wait", f"--name={name}", "--window-id", str(window_id),
                    "--state", state, "--timeout-ms", str(timeout_ms), "--session-id", session_id]
            if pid is not None:
                args.extend(["--pid", str(pid)])
            return image_result(await cli(*args))

    @server.tool()
    async def wayfire_observe() -> CallToolResult:
        """Get a fresh PNG of the attached session, including after external focus changes."""
        if stopping or busy.locked() or not session_id:
            raise ValueError("ADAPTER_BUSY_OR_NO_SESSION")
        async with busy:
            return await capture()

    @server.tool()
    async def wayfire_act(
        action: Action, target: WindowTarget | None = None, pin: RequestPin | None = None,
    ) -> CallToolResult:
        """Execute one Wayfire action against the last returned image and return a new PNG.
        Inspect the image before input. Examples include {"type":"click","x":30,"y":20,"button":"left"}
        and {"type":"type","text":"hello"}. Other types include move, double_click, drag (path of
        x/y points), scroll (x, y, scroll_x, scroll_y), keypress (keys), wait (duration_ms),
        wait_for (condition and timeout_ms), wait_stable (frames, optional region), observe_window (window id and optional pid), and
        click_element (element_ref from the current image), or observe_view (view with region,
        window, max_width, or max_height). Use returned image pixels for pointer coordinates. For type or keypress, provide target {id,pid} to guard the
        focused window from the last PNG. Set via_clipboard only with authorization to overwrite
        the clipboard. A key_sequence requires a window target and accepts constrained chords
        and brief waits. With an explicit pin, resend the same request after a lost reply.
        If a replayed image is no longer current, observe before further input.
        """
        nonlocal observation_id
        if stopping or busy.locked() or not session_id or (pin is None and not observation_id):
            raise ValueError("ADAPTER_BUSY_OR_OBSERVATION_REQUIRED")
        if pin is not None and pin.session_id != session_id:
            raise ValueError("UNKNOWN_SESSION")
        async with busy:
            context = pin.model_dump() if pin is not None else {
                "session_id": session_id, "observation_id": observation_id,
                "request_id": uuid.uuid4().hex,
            }
            envelope = {**context, "action": action.model_dump(exclude_unset=True)}
            if target is not None:
                envelope["target"] = target.model_dump(exclude_unset=True)
            observation_id = None
            result = await cli("act", body=envelope)
            if pin is None:
                return image_result(result)
            status = await cli("status")
            current = (status.get("session_id") == session_id
                       and status.get("observation_id") == result["observation_id"])
            result["observation_current"] = current
            return image_result(result, adopt=current)

    @server.tool()
    async def wayfire_pause() -> dict:
        """Interrupt the attached session, release held input and discard its observation."""
        nonlocal observation_id
        if stopping or not session_id:
            raise ValueError("NO_ATTACHED_SESSION")
        observation_id = None
        return await cli("pause", "--session-id", session_id)

    @server.tool()
    async def wayfire_resume() -> CallToolResult:
        """Explicitly resume the attached paused session and return a fresh PNG."""
        if stopping or busy.locked() or not session_id:
            raise ValueError("ADAPTER_BUSY_OR_NO_SESSION")
        async with busy:
            return image_result(await cli("resume", "--session-id", session_id))

    @server.tool()
    async def wayfire_stop() -> dict:
        """Stop the attached desktop session, including an in-progress action, and report cleanup."""
        return await stop_session()

    return server


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path,
                        default=Path(__file__).resolve().parent / "target/release/wayfire-computer-use")
    create_server(parser.parse_args().binary.resolve()).run(transport="stdio")
