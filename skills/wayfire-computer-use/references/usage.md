# Rust runtime usage

Run `./install.sh` from the skill directory to build and install into
`~/.agents/skills/wayfire-computer-use/`. Rerun it from the source copy to
update the installation. The optional Wayfire plugin is built separately.

To run directly from a source copy, build once:

```bash
./build.sh
./target/release/wayfire-computer-use doctor
./target/release/wayfire-computer-use start
```

For one authorized Portal selection click (with explicit selection when several outputs exist):

```bash
./target/release/wayfire-computer-use start --output HEADLESS-8 --auto-select-output
```

This uses a pointer-only Wayland device, not wlrctl. It requires an explicit output name when multiple outputs exist, checks for a new same-user slurp monitor-selector process, allows setup time, moves within the selected output using output binding, then sends one click. The old --auto-select-single-output spelling remains an alias. The start notification precedes the click. Selector process discovery is not input-grab acknowledgment; concurrent selectors or disappearance prevent a reliable association. Never silently repeat a click. selector_click_may_have_executed conservatively records an uncertain startup side effect.

The runtime controls one selected normal-orientation output at scale 1. A sole output is automatic; with several outputs, --output NAME is mandatory. Duplicate output names, overlapping identical output geometry, missing virtual-pointer v2 output binding, and unsupported selected-output transform/scale fail before ordinary input. The full layout is still tracked to reject stale observations after changes. Rust explicit secondary-output selection has passed private dual-output integration and current-desktop GTK tests on HEADLESS-8 alongside eDP-1. This validates the tested scale-1, normal-orientation configuration, not arbitrary layouts or toolkits.

Start returns session_id, observation_id, screenshot_path, dimensions, output and layout_version. View the screenshot, then pass one envelope on stdin to `act`:

```json
{"request_id":"r-1","session_id":"COPY_FROM_START","observation_id":"COPY_FROM_START","action":{"type":"click","x":300,"y":213,"button":"left"}}
```

Read the result and actually view its new screenshot before deciding the next action. `validate` accepts an action object alone on stdin and sends no input. `status` and `capabilities` report the current session. `release_all` (also accepted as release-all) is a management recovery command. `stop` waits for cleanup and notification submission attempts, including when it arrives after cleanup has already started. The control socket continues accepting stop/status until the final result is published; check it even when status is stopped.

The convenience form `act --latest` returns the submitted envelope in `resolved_envelope`, including the input observation and action content. Identical request IDs return the cached response without replaying input. IDs with different content fail. Native key mode rejects non-BMP text as a whole before input with UNSUPPORTED_NON_BMP_TEXT; clipboard paste requires explicit opt-in. A failed action can be partially executed: action_executed is conservative, not a guarantee that every event completed. Observe before deciding further work; the skill workflow stops/restarts on mapping or capture failure. A successful screenshot is never fabricated for an executed action whose capture failed.

The same binary starts an owner and input-worker process. The owner runs in an independent session, surviving launcher process-group cleanup after readiness; until readiness it retains a parent-death guard. The input worker retains its parent-death guard for the owner lifetime. The owner holds an exclusive per-display lock in a mode-0700 XDG_RUNTIME_DIR subdirectory shared with the legacy lock convention, plus a compositor-level lock shared with capture probes and standalone focus. The latter is keyed by the actual Wayland server PID and canonical socket directory, so alternate display spellings or client runtime directories cannot bypass it. Control requires an identifiable, named filesystem Wayland server socket; unnamed socket-pair transports fail explicitly. Its socket and metadata/images are private. Screenshots are removed at stop; orphan images from a forcibly killed owner are removed at the next locked start. Request bodies/text are not written to runtime logs. The effective idle timeout is reported as `idle_timeout_secs` in status and capabilities. Configure it at start with `--idle-timeout-secs` or `--idle-timeout`. Sessions stop after the configured idle interval (five minutes by default), worker death, Portal frontend/wlr backend owner release or replacement, loss of the service monitor/session bus, a confirmed Portal Session Closed signal, or a permanent capture error. Capture health is checked every 100 ms independently of the action lock; a frame timeout alone is not a permanent stream error. There is no automatic session recreation or input replay after recovery. Confirmed session closure skips the already-removed remote object during cleanup. Service monitoring is installed before CreateSession and can cancel input while the PipeWire stream is still alive. After service identity loss, cleanup does not call the missing/replacement service; PORTAL_SERVICE_LOST records that remote session closure could not be confirmed. Wayland roundtrips have a three-second deadline; input actions have a 30-second limit. Text delivery uses experimental 50 ms settling waits before and after ASCII key events and around Unicode keymap changes, including restoration. Large text may time out after partial execution; the 10,000-code-point validation ceiling does not imply it fits in 30 seconds. Emergency stop permanently revokes its input worker: queued Execute requests cannot clear an already-delivered cancellation signal. Cleanup/release requests remain available. Stop terminates an unresponsive worker after a bounded wait and reports cleanup uncertainty. Completed connection tasks are reaped during normal operation and shutdown, rather than being retained for the session lifetime.

Doctor and active status report the logind lock hint. A reported lock cancels the session. An active session may capture the lock screen; stop input when it is observed. See [lock-screen feedback](troubleshooting.md#lock-screen-feedback).

Normal stop, cancellation and idle/worker failure attempt one end notification after device cleanup and lock release. Start notification failure prevents ordinary input. SIGKILL of the owner or entire process group, compositor failure, bus loss and system shutdown cannot guarantee notification delivery. Notification submission is not proof of user acknowledgment.

## Window management

The Rust executable directly implements Wayfire IPC window discovery and focus requests; no Python or wlrctl is used:

```bash
./target/release/wayfire-computer-use toplevel list
./target/release/wayfire-computer-use toplevel focus --id 123 --pid 456
```

These optional commands require Wayfire's ipc and ipc-rules plugins and an absolute WAYFIRE_SOCKET inherited from the intended desktop. The socket and server peer must belong to the current user. Before focus, the CLI additionally requires the IPC server PID to match the server actually reached through the current Wayland connection; owner-managed focus remains pinned to the owner's original compositor PID. Read-only list does not perform this additional Wayland check. Missing/unavailable IPC fails explicitly; the CLI does not discover other sessions, alter compositor configuration or fall back to another tool. Existing capture/input commands do not require these plugins.

`list` is read-only and returns status=ok and a toplevels array sorted by ID. Each item includes id, title, app_id, pid (null when unknown), output_name/output_id, logical geometry when available, activated, minimized, fullscreen and focusable. Only mapped application toplevels are included; shell/layer surfaces and unmapped windows are excluded. Empty lists are valid. Same-title windows remain separate IDs. IDs refer to the current compositor lifetime; list again after compositor restart or window closure. `--pid` optionally pins process identity and rejects a mismatch before requesting focus.

`focus` requests one exact ID, then checks both its activated state and Wayfire's get-focused-view result. A successful result has status=focused, focus_confirmed=true and the current toplevel metadata. This confirms compositor active-view state at observation time, not future key delivery or the absence of a popup, input-method grab or lock screen. The window manager may switch workspaces or restore a minimized window as part of its focus policy. These commands create no Portal session or virtual input device and submit no control notification on their own. Each IPC phase has a three-second deadline and a four-MiB response limit.

Without a control owner, focus acquires both the per-display and compositor-level control locks. If another display spelling reaches an already-controlled compositor, the standalone request returns SESSION_BUSY rather than bypassing that owner. With an owner, it goes through the same action queue as native input, so it cannot redirect an in-progress text action. Owner-managed focus only accepts a window on the selected output. Unscoped CLI focus preserves its original behavior. An owner-managed attempt reaching IPC invalidates the previous observation, including rejection or uncertain completion, and returns `session_id` with `observation_id=null`. Request and view a new screenshot before ordinary input:

```json
{"request_id":"after-focus-1","session_id":"COPY_FROM_FOCUS","observation_id":null,"action":{"type":"screenshot"}}
```

Pass `toplevel focus --id ID --pid PID --session-id SESSION` to require a specific active owner and return a fresh screenshot whose focus still matches the target. This is the path used by the MCP adapter. A verified preflight rejection keeps the current observation. A focus request that may have been sent invalidates it, including when capture or verification fails afterward.

Focus is a management command, not an additional standard action type. It does not use act's request-ID deduplication. On error, inspect focus_request_may_have_executed; true means the request may have affected the desktop despite missing confirmation. Never retry automatically. Preparing/stopping/busy owners fail explicitly, with no standalone fallback after an owner has been contacted. Window metadata and successful focus do not replace the required PNG observation for mouse/keyboard work.

## Bound session image storage

Use `start --image-retention COUNT` to retain up to COUNT recent PNGs
(1–1000). The current observation is kept until it is replaced or invalidated.
The default keeps session PNGs until stop. Attaching to an existing owner
does not change its policy. An explicitly different limit fails with
`ACTIVE_RETENTION_MISMATCH`.

Request IDs still deduplicate side effects after an old PNG is removed.
An exact replay whose image has expired returns `REPLAY_IMAGE_EXPIRED`
with the saved execution status. View a fresh screenshot before further
input. A second caller can expire a returned PNG before the first caller
reads it when retention is small. Stop removes the remaining session images.

## Pause or stop control

Use `pause` to interrupt a running action, release held inputs and discard
the current observation. Input requests are refused while paused. Use
`resume` explicitly to keep the same owner, worker and Portal session and
get a fresh screenshot before acting. Pass `--session-id SESSION` to pin
either command to a known owner. Paused sessions still accept `stop` and can
reach their normal idle timeout. Previously delivered input can remain in
the application. Inspect the result after resuming before choosing another
action.

For an emergency keyboard shortcut, enable Wayfire's `command` plugin and
choose an unused combination in `wayfire.ini`. Replace the path with the
absolute installed executable, which runs in the same Wayland environment.

```ini
[command]
always_binding_computer_use_stop = <ctrl> <alt> KEY_ESC
command_computer_use_stop = "/absolute/path/to/wayfire-computer-use/target/release/wayfire-computer-use" stop
```

### Limit input to selected applications or windows

Set `--allow-app-id APP_ID` or `--allow-window ID:PID` when starting an
owner. Repeat either flag to allow multiple targets. Window rules bind to
the current compositor PID metadata even if you omit `:PID`. App IDs are
matched exactly. The optional Wayfire integration under `takeover/` must
be active and the Portal source must be selected manually for scoped
sessions.

Before focus, the owner checks the requested target and output. For
keyboard input it checks the observed identity and actual keyboard focus
node. For pointer actions, including element clicks and drags, it verifies
Wayfire's scene hits and the cursor target before delivery. Background
points, unresolved targets and paths across multiple windows are
rejected. Source checks and virtual input delivery are separate
operations, so the compositor can still change target or handle a global
binding in between.

These rules constrain this owner's input and focus requests. Apps can
declare their own app IDs, and the entire selected output remains
visible in screenshots, including unrelated windows. These checks do not provide application isolation or capture privacy.

### Show status and guide a desktop user

Start with `--overlay` to display a Wayland layer-shell status badge on
the selected output. It uses an empty input region, reserves no desktop
space and requests no keyboard focus. Send a `guide` action with a
rectangle in the current image to outline the target. Omit the rectangle
to dismiss the outline. Pause clears the outline and changes the badge
to Paused. Stop destroys the whole surface.

For a read-only session, use `--guidance-only --overlay`. Select the
capture output manually in the Portal. This mode creates no input
devices and refuses input and focus requests. The selected display and
its unrelated content still appear in the capture.

The overlay was visible in Portal captures on the tested private
Wayfire setup, including the status badge and target outline. Other
capture backends may compose layers differently. The default headless
runtime creates no overlay.

### Pause on physical input

This optional mode uses the Wayfire plugin under `takeover/`. Build it
with `takeover/build.sh` against your compositor's Wayfire development
headers. Put the resulting library in a directory Wayfire loads plugins
from and enable `computer_use_input_activity` and `ipc` in Wayfire.
The ordinary runtime and build do not require this plugin.

Check `doctor` for `input_activity_supported`. Start with
`--pause-on-physical-input` only if you want automatic pause. The owner
refuses this option if the detector is unavailable. While enabled, it
pauses on reported libinput activity, unverified activity, detector reset
or loss. Read `pause_reason` in status and use explicit resume when ready.
The detector samples counters at 50 ms intervals, so already delivered
input can remain.

The plugin distinguishes registered Wayland virtual keyboards and pointers
from libinput-backed devices. It reads aggregate counters for key, pointer,
button, scroll and touch-down events, without recording keys or coordinates.
Libinput classification cannot distinguish hardware from every kernel-level
virtual device. The private tests used real Wayland synthetic input and a
separate test-only counter injection. Physical hardware was outside that
test.

## Dependencies

Runtime: the compiled Rust executable, libpipewire-0.3 and its SPA support, libxkbcommon/keymap data, the Linux C/system libraries linked by the build, a Wayfire session exposing the virtual-pointer/keyboard protocols, D-Bus, a notification service, PipeWire and a Screenshot/ScreenCast-capable desktop portal. Window-management commands additionally use Wayfire IPC as described above. The session's PipeWire policy manager must connect capture streams. Python, pip, GStreamer, notify-send, wayland-info, wlrctl, a compiler and a separate C helper are not runtime requirements.

Build: a compatible Rust/Cargo toolchain, a C compiler for native binding build steps, pkg-config, PipeWire/SPA and xkbcommon development files, and libclang for generated PipeWire bindings. Cargo.lock pins the dependency resolution. Binaries target the build machine's Linux ABI; this is not a promise of a universally static executable. Check `ldd target/release/wayfire-computer-use` when packaging.

`probe-capture --output NAME --path FILE [--auto-select]` is a diagnostic capture-only command. Its explicit selector automation can target a confirmed named output, including a headless test output; ordinary sessions use the same explicit-selection and geometry checks, with the selected transform/scale limits above. It acquires the per-display lock and closes its Portal session on exit.

Use `toplevel wait --app-id ID` or `toplevel wait --title-regex REGEX` to wait for a mapped window. Add `--state focused` for activation or `--state mapped` for the default. The timeout is in seconds (`--timeout-secs`, 1–120). Polling is read-only. Pass `--session-id SESSION` to either `toplevel list` or `toplevel wait` to bind it to an active owner. Stopping that owner interrupts a pending scoped window wait.

## Locate accessible controls

Use `ui tree --window-id ID` to inspect a mapped window, or `ui find --window-id ID --role button --name "Save"` for exact accessible-name matches. Omitting the ID in `ui find` selects the uniquely activated mapped window. Results include the output name, a depth-first list with role, name, states and depth, output-local bounds and a center when available. Use `center` for the selected output's screenshot; `desktop_center` includes the output's logical layout offset. Multiple matches require disambiguation. Missing geometry or an off-output center yields null coordinates.

The commands read the AT-SPI bus and Wayfire IPC. Window correlation uses the application's bus PID and window title. The root's window-relative extents must match a unique coordinate origin from Wayfire's geometry or base geometry (including client-side shadows). Missing services, duplicate window identities and unverified coordinate mappings produce errors. Private scale-1 secondary-output tests verified buttons in GTK 3, native Wayland KDialog, an Xwayland Zenity question dialog, a Chromium app window and an Electron BrowserWindow. The Qt probe enabled QT_LINUX_ACCESSIBILITY_ALWAYS_ON. Browser probes enabled the private AT-SPI service, supplied its address and forced complete renderer accessibility; the Electron fixture also enabled application accessibility. Applications must expose a matching accessible window.

Prefer accessibility reads for discovery and state, then inspect the current screenshot and focus. Use ordinary keyboard input for Enter, Escape, Tab, mnemonics or shortcuts when appropriate. For a pointer action, verify the returned output and visible target before using its center. Accessible bounds alone cannot establish visibility through overlapping windows.


### Wait for a button

With an active session, use `ui wait --window-id ID --pid PID --name "Save" --state enabled --timeout-ms 5000`. Omit `--pid` when unavailable from listing. Add `--session-id SESSION` to pin a known session. The wait requires the window on the selected output and reads the same exact-name button matches as `ui find`.

Use `--state present` to accept one accessible match even if disabled. The default `enabled` requires both the AT-SPI `Enabled` and `Sensitive` states. Inspect the returned screenshot before acting. Enabled accessibility states alone do not establish visibility or keyboard focus.

One deadline (1–30,000 ms, default 10,000) covers the owner's queue, polling, validation and fresh capture. `stop` interrupts a pending wait. A successful wait sends no input and returns a new observation and the matching `control`. `UI_WAIT_TIMEOUT` means the wait ran out of time. `UI_CONTROL_AMBIGUOUS` identifies duplicate matches, `UI_WINDOW_CHANGED` identifies a lost or changed window, and accessibility failures such as `ATSPI_BUS_UNAVAILABLE` and `ATSPI_WINDOW_NOT_FOUND` identify unavailable discovery.
