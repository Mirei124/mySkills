# MCP stdio adapter

The installer includes the Rust executable. For a source-only copy, run `./build.sh` first. Configure the MCP host to launch the following stdio server, replacing the example path with the absolute installed path. The host process needs the same Wayfire, Portal, PipeWire and session-bus environment as the CLI.

```json
{
  "mcpServers": {
    "wayfire-computer-use": {
      "command": "uv",
      "args": ["run", "--script", "/absolute/path/to/wayfire-computer-use/mcp_server.py"]
    }
  }
}
```

The adapter declares its Python MCP SDK dependency in the script. The first uv run needs access to the package index or a populated cache. An interpreter with that SDK installed can also launch the script directly. Use `--binary PATH` to select another build of the matching Rust CLI.

| Tool | Use |
|---|---|
| `wayfire_text_preflight` | Estimate native text delays and report clipboard payload eligibility without sending input. |
| `wayfire_doctor` | Read backend diagnostics without creating a session or sending input. |
| `wayfire_status` | Read the current owner's status and observation ID. Does not attach. |
| `wayfire_capabilities` | Read the current owner's supported actions and capabilities. |
| `wayfire_release_all` | Release held input through the attached owner for recovery. |
| `wayfire_start` | Start a session or attach to the active session. Supply `output` when several outputs exist. Pass `auto_select_output: true` only when the user authorized the Portal selector click. Returns an image. Optionally set `image_retention`, `pause_on_physical_input`, `overlay` or `guidance_only` when creating an owner. Supply `allow_app_id` or `allow_window` lists to opt into scoped input. |
| `wayfire_toplevel_list` | Read mapped Wayfire windows with IDs, PIDs, outputs and activation state. |
| `wayfire_toplevel_wait` | Wait for a mapped or focused window with `app_id` or `title_regex`. Supply `state` and a timeout in seconds (1–120). |
| `wayfire_toplevel_focus` | Focus an identified window on the attached session's output with `id` and optional `pid`. Returns a fresh PNG on success. |
| `wayfire_observe` | Capture a fresh image in the attached session. Use after another client acts or focuses a window. |
| `wayfire_ui_find` | Read matching controls by role and exact name in the focused or specified window. Compare the returned output and center with the current screenshot. |
| `wayfire_ui_tree` | Read the accessible tree by window ID. Both discovery tools leave the last observation intact. |
| `wayfire_ui_wait` | Wait for a single named button in `window_id` with optional `pid`, `state` (`present` or `enabled`), and `timeout_ms`. Returns a fresh PNG without sending input. |
| `wayfire_act` | Pass one bare action under `action`, using [the CLI action fields](actions.md). Inspect the last returned PNG first. `wait_stable` accepts an optional pixel rectangle under `region`. Provide optional `target: {"id": ..., "pid": ...}` for guarded `type` or `keypress`. By default the adapter pins the current observation ID and generates a new request ID per call. |
| `wayfire_pause` | Interrupt the attached owner, release held inputs and discard its current observation. |
| `wayfire_resume` | Resume the paused owner explicitly and return a fresh PNG. |
| `wayfire_stop` | Stop the attached owner and inspect its cleanup result. Can interrupt an action, focus request, button wait or attached window wait. |

An image result contains JSON metadata followed by a base64 PNG image content block. Use an MCP host that displays image results. Call actions sequentially. After an error or a lost reply, observe before deciding on further input. Repeating a tool call creates a new request and can repeat a side effect. The typed action argument mirrors the CLI action schema. Use an explicit pin when replay must preserve the owner request identity. An optional storage limit can expire PNGs. If the PNG expires before the adapter reads it, observe again before sending input.

Use `wayfire_act` with a [guide action](actions.md#guide-a-desktop-user) to display a target outline. Enabled layer-shell pixels can appear in the returned PNG.

Use `wayfire_act` with `{"action":{"type":"observe_view","view":{"window":{"id":48,"pid":3120},"max_width":640}}}`
for a cropped PNG. Pointer actions following that result use the pixels in
the returned image. See [image views](actions.md#cropped-or-downsampled-images).

Use `wayfire_act` with `{"action":{"type":"observe_window","window":{"id":48,"pid":3120}}}`
for a PNG with window metadata and bounded AT-SPI controls. The typed `wait_for` action accepts [window, accessibility and pixel conditions](actions.md#wait-for-an-observed-change). Use
`{"action":{"type":"click_element","element_ref":"COPY_ID"}}` after viewing
the image. The reference is valid only with that observation.

For example, list windows and use the selected result in `wayfire_toplevel_focus` with `{"id":48,"pid":3120}`. After inspecting the PNG, call `wayfire_ui_wait` with `{"window_id":48,"pid":3120,"name":"Save","state":"enabled","timeout_ms":5000}`. Inspect that image before a guarded shortcut, such as `{"action":{"type":"keypress","keys":["CTRL","S"]},"target":{"id":48,"pid":3120}}`.

Listing windows and waiting for a toplevel leave the last observation intact. Focus and button waiting require an attached owner. If focus may have changed the desktop and fails, get a fresh image with `wayfire_observe`. Other clients' observations from before a successful or uncertain focus request are also stale.

## Replay an explicit request

Include a `pin` containing the attached `session_id`, the observation ID
from the PNG you inspected, and a caller-generated `request_id`.

```json
{
  "action": {"type":"keypress","keys":["CTRL","S"]},
  "target": {"id":48,"pid":3120},
  "pin": {"session_id":"s-COPY","observation_id":"o-COPY","request_id":"save-1"}
}
```

After a lost reply, pass the same pin and action arguments to retrieve the
owner's saved result. A changed request with the same ID fails, and a pin
from another session is rejected. A historical reply may still contain an
image with `observation_current: false`. View a new observation before
further input in that case. An expired retained image produces
`REPLAY_IMAGE_EXPIRED` without repeating the action.

Stop explicitly when finished. On orderly server shutdown the adapter also requests cleanup for the owner it created. Sessions attached from another client stay under that client's control unless explicitly stopped. After abrupt termination the owner's idle timeout still applies.
