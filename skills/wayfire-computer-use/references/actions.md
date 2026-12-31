# Actions and compatibility

The Rust runtime validates action objects and envelopes with strict serde types and preflight checks before dispatch. Unknown fields and unsupported values are rejected.

| Action | Required fields | Behavior |
|---|---|---|
| screenshot | none | Capture exactly once; no input |
| guide | optional region | Show or dismiss a desktop target outline when the overlay is enabled |
| observe_view | view | Get an explicit crop or downsampled observation |
| observe_window | window with id and optional pid | Get a fresh full image and accessible controls for one mapped window |
| click_element | element_ref | Resolve a control from the current observation and click its verified center |
| wait | optional integer `duration_ms` (0–30000) | Wait for the specified duration (default 250 ms), then capture |
| wait_for | condition, timeout_ms | Wait for a scoped window, accessibility or pixel condition |
| wait_stable | frames (2–60), optional region | Capture after consecutive identical fresh RGB frames across the full screen or within the selected rectangle. The capture deadline is eight seconds. |
| move | x, y | Absolute image-pixel position |
| click | x, y, button | Move, press and release |
| double_click | x, y | Two left clicks |
| drag | path | Hold left button across path points |
| scroll | x, y, scroll_x, scroll_y | Move then emit vertical/horizontal axes |
| key_sequence | steps and an envelope target | Run a bounded sequence of verified keyboard chords and waits |
| keypress | keys | Chord, then release all |
| type | text | Input text, then release all |

Pointer actions optionally accept keys (array or null); unknown fields fail. Coordinates are integers, with booleans rejected, and must lie inside the current image. Click buttons left/right/wheel/back/forward match the public enumeration; middle is a local alias of wheel. The axis conversion is 10 requested pixels per Wayland axis unit; in private Chromium 158 and Electron 44 windows at scale 1, requests of +80, +160 and −80 on each axis moved the page by +96, +192 and −96 CSS pixels on each axis. Applications control the final scroll distance.

Native key input is restricted to BMP code points (U+0000 through U+FFFF, with unsupported controls still rejected). Any non-BMP character rejects the entire action before input with UNSUPPORTED_NON_BMP_TEXT; no valid prefix is sent. This covers many emoji, supplementary CJK and musical symbols. Previous GTK emoji results are historical observations, not current supported capability. Native text is limited to 10,000 code points, drag paths to 1,000 points and at least two points. The 30-second action deadline includes execution overhead. The idle timeout defaults to five minutes. Set it when creating the owner with `start --idle-timeout SECONDS` (1–3600). Large Unicode text can exceed the input-action timeout; partial execution is reported conservatively.

Keys include CTRL, SHIFT, ALT, SUPER, ENTER, TAB, ESC, BACKSPACE, DELETE, HOME, END, PAGEUP, PAGEDOWN, arrows, SPACE, F1-F12 and ASCII alphanumeric keys. CONTROL, ESCAPE, RETURN, ARROWLEFT/RIGHT/UP/DOWN and META have explicit aliases. CMD is unsupported and is never silently translated to CTRL. Shortcut keycodes follow the helper's controlled US keymap. ASCII text holds each modifier state through experimental 50 ms waits before and after key delivery. Unicode uses a temporary keymap with experimental 50 ms client-settling delays, explicitly resets modifiers and waits after restoring the base map; Chinese and a checkmark passed in GTK 3. A current-desktop Typora test verified fcitx5 shuangpin composition, commit and cancellation. Native key input rejects supplementary-plane emoji. Explicit clipboard input delivered mixed Unicode including emoji, supplementary CJK and a combining mark to Chromium, Electron, Qt, Xwayland Zenity and Kitty in private tests.

The request envelope and session metadata are local extensions, not OpenAI native fields. The skill does not register a computer tool. The optional [MCP adapter](mcp.md) returns inline PNGs.

## Guide a desktop user

With `start --overlay`, send
`{"type":"guide","region":{"x":200,"y":120,"width":300,"height":200}}`
to show a click-through outline on the selected desktop output. The
rectangle uses pixels from the current observation, including its
crop transform if present. Send `{"type":"guide"}` to dismiss the
outline. It sends no input and returns a fresh observation.

## Cropped or downsampled images

Use `observe_view` to request a specific image. The `view` object can
include a `region` in full-output pixels or a `window` with ID and optional
PID. Omit both to use the full output. Set `max_width`, `max_height`, or both
to bound the returned PNG without upscaling.

```json
{"type":"observe_view","view":{"region":{"x":200,"y":120,"width":400,"height":200},"max_width":200}}
```

The metadata reports the returned PNG's `width` and `height` and an
`image_view` object with original dimensions, source crop origin and
dimensions, and horizontal and vertical scales. A window crop uses its
visible intersection with the selected output. It includes any other
pixels covering that rectangle, including menus and overlapping windows.

Pointer coordinates use the last returned PNG's pixels. Each image pixel
maps to the original output pixel sampled by center-based nearest-neighbor
downsampling. Window crops also recheck the window identity and geometry
before mapping points. If they changed, get a fresh image. A regional
stability wait from a derived image compares the entire source rectangle
covered by the selected image region. Ordinary screenshot and action
results return full images.

## Observe a window and use its controls

Use `{"type":"observe_window","window":{"id":48,"pid":3120}}` in an
ordinary action envelope. The window must be on the selected output. The
result includes the fresh full PNG, `window`, `window_focused`, and up to
128 accessible tree nodes under `controls`. A node with a ready, named,
actionable control inside the output can include an opaque `element_ref`.
`controls_truncated` indicates when the tree exceeded the response limit.

After viewing the image, send `{"type":"click_element","element_ref":"COPY_ID"}`
with its observation ID. The owner resolves the named control again, checks
its AT-SPI object identity, window and bounds, and requires a focused target
window. Multiple visible matches, a changed target, disabled controls and
potential overlap from another mapped window fail before pointer input. A
fresh observation invalidates prior references. The click uses a simulated
left button event at the verified center and returns a fresh observation.

Check the PNG for occlusion, including popups and overlays that the window
listing may omit. Window, accessibility, capture and pointer events travel
on separate connections, so the target can still change between verification
and delivery.

## Regional stability

Give `wait_stable` a rectangle in observation pixels to compare a specific
screen region. Coordinates identify the top-left pixel and extents. The
rectangle must be nonempty and fit within the current observation.

```json
{"type":"wait_stable","frames":4,"region":{"x":200,"y":120,"width":300,"height":200}}
```

The comparison counts distinct fresh frames with increasing capture timestamps.
It compares each pixel's RGB bytes within the rectangle and restarts the count
when those pixels change. Motion outside the rectangle is ignored. An input
stream that stops producing fresh frames times out. A successful wait sends no
input and returns a fresh full image. Stop interrupts the wait, and layout
changes invalidate the old observation. The rectangle checks pixels only. To
verify accessibility state, use [button waiting](usage.md#wait-for-a-button).

## Wait for an observed change

Use `wait_for` in the current action envelope with a `condition` and
`timeout_ms` from 1 to 30,000. The same budget covers condition polling and
fresh capture. The wait sends no input. Stop and pause interrupt it.

| Condition kind | Fields | What is checked |
|---|---|---|
| `window_closed` | `window` | An initially identified mapped window disappears from Wayfire. |
| `control_disappeared` | `control` | One initially visible control becomes unavailable or hidden. |
| `text_visible` | `window`, `text` | A showing and visible accessible name or text contains the given text. Text-interface reads are limited to 4096 characters per node. |
| `selected` | `control` | One visible control has the AT-SPI Selected state. |
| `value_changed` | `control` | The same visible AT-SPI Value object differs from its value when the wait began. |
| `region_changed` | `region` | At least one pixel differs from the region in the pinned PNG. |

A window uses `{"id":ID,"pid":PID}`. A control carries its `window`,
`role` and exact accessible `name`. A region uses the current PNG's
`x`, `y`, `width` and `height`, including cropped and downsampled PNGs.
The wait reports ambiguity, missing accessibility, identity changes and
`CONDITION_WAIT_TIMEOUT` separately. The full screenshot returned after a
successful wait may reflect further application changes.

```json
{"type":"wait_for","condition":{"kind":"text_visible","window":{"id":48,"pid":3120},"text":"Export complete"},"timeout_ms":5000}
```

## Guarded keyboard actions

For a targeted `type` (including clipboard paste) or `keypress`, add a `target` to the action envelope using the window ID and PID from the viewed image's `focused_target` metadata. The target belongs to that observation and its selected output. If Wayfire provides a PID, the owner checks it even when the caller omits it. An image with a null `focused_target` cannot authorize guarded input.

```json
{"session_id":"s-example","observation_id":"o-example","request_id":"edit-1","target":{"id":48,"pid":3120},"action":{"type":"type","text":"Hello"}}
```

The input worker verifies the Wayfire seat's focused toplevel before sending keys and before replacing the clipboard. It rechecks during native text and shortcut delivery. A failed check returns a `FOCUS_GUARD_*` error, invalidates the observation and releases held input. `action_executed: true` means keys or a clipboard change may already have occurred. Observe again to assess the result. The guard never requests focus or replays an action. Pointer clicks and unguarded keyboard actions retain their existing behavior.

Wayfire IPC and virtual keyboard delivery are separate operations. Focus can change between a check and an event, or switch away and back between checks. The check identifies a compositor toplevel, with the same limits for popups and input-method grabs as verified focus.

## Preflight long text

Run `text-preflight` with `{"text":"..."}` on stdin, or call
`wayfire_text_preflight` over MCP, to estimate native delivery time and
check payload eligibility without touching the desktop or clipboard.
The estimate reports scheduled delays from the native key path. Expect
additional time for keymap changes, Wayland round trips and focus checks.
The input deadline is 30 seconds, separate from subsequent capture.

For large text or supplementary Unicode, explicitly authorize changing
the clipboard and send `{"type":"type","text":"...","via_clipboard":true}`.
The clipboard path uses one selection offer and one paste chord. It
supports up to 32,768 code points and 65,536 UTF-8 bytes, subject to the
overall request size limit. Native input remains available with its
existing delays and 10,000-code-point limit. Neither preflight nor an
unsupported native request switches modes automatically.

Paste uses Ctrl+V by default. Pass `"shift_paste":true` where a terminal
expects Ctrl+Shift+V. If an action reports possible partial execution,
observe the resulting state before choosing further input.

## Guarded keyboard sequences

Use `key_sequence` for up to 16 short operations against the same verified
focused window. Set the envelope's `target` from the observation's
`focused_target`. Each `keypress` step accepts letters, digits, Space or Tab
with optional Shift, navigation keys (arrows, Home, End, Page Up and Page
Down) with optional Ctrl and Shift, or Ctrl+A. The allowlist excludes
submission, deletion, file commands, window closing and clipboard
shortcuts. Applications can bind even these allowed combinations to
custom actions, so verify what each chord will do in the target. Each wait
can last up to 1000 ms, with at most 5000 ms in waits across a sequence.

```json
{"type":"key_sequence","steps":[{"type":"keypress","keys":["CTRL","A"]},{"type":"keypress","keys":["B"]}]}
```

The worker verifies focus before each step and delivery and during waits.
It releases keys after each chord and stops on uncertainty. The result
reports `steps_completed` when the worker can confirm progress, along with
`action_executed` when any key may have been delivered. A successful
sequence returns a fresh image. Inspect it before further input. Replay
the exact original request ID and body only to retrieve a saved result,
without resending the sequence.

## Rust implementation

The default runtime is the bundled Cargo project's executable. The action/envelope schema is enforced by strict serde types and preflight checks; the supervised input worker is another process of that same binary. No Python, GStreamer or standalone C helper is used. Screenshot freshness is checked against negotiated PipeWire header timestamps, with checked buffer planes/stride/offset and packed RGB conversion. Input targets one selected normal-orientation output at scale 1; multiple outputs require explicit selection and virtual-pointer v2 binding.

Clipboard mode uses the native Rust data-control client and requires compositor data-control support. Send `{"type":"type","text":"😀𠀀","via_clipboard":true}` only with authorization to overwrite the clipboard. The previous clipboard contents are lost. The input worker serves the new selection until replacement or session shutdown. Clipboard managers may retain a copy. Ctrl+V is the default shortcut. Add `"shift_paste":true` for applications using Ctrl+Shift+V. Confirm delivery from the resulting observation.
