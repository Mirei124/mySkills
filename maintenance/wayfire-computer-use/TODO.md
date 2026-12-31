# Wayfire computer use roadmap

The shared desktop remains the default. Improve target accuracy, user control and the cost of observing each result. Keep the Rust CLI self-contained and the MCP adapter optional. Each ticket owns its acceptance checks and evidence.

| Ticket | Outcome | Status |
| --- | --- | --- |
| [WF-001](tickets/WF-001-focus-guard.md) | Guard targeted keyboard input | Complete |
| [WF-002](tickets/WF-002-button-wait.md) | Wait for a button | Complete |
| [WF-003](tickets/WF-003-mcp-windows.md) | Manage windows through MCP | Complete |
| [WF-004](tickets/WF-004-observation-benchmark.md) | Establish the observation baseline | Complete |
| [WF-005](tickets/WF-005-region-stability.md) | Wait for a stable region | Complete |
| [WF-006](tickets/WF-006-joint-observation.md) | Observe a window and click a verified element | Complete |
| [WF-007](tickets/WF-007-image-views.md) | Crop and resize observations | Complete |
| [WF-008](tickets/WF-008-pause.md) | Pause and resume a session | Complete |
| [WF-009](tickets/WF-009-capture-cost.md) | Reduce capture latency and bound image storage | Complete |
| [WF-010](tickets/WF-010-mcp-controls.md) | Complete MCP management and action contracts | Complete |
| [WF-011](tickets/WF-011-conditions.md) | Wait for changes in windows, controls and pixels | Complete |
| [WF-012](tickets/WF-012-tasks.md) | Measure desktop task completion | Complete |
| [WF-013](tickets/WF-013-takeover.md) | Pause on verified physical input | Complete |
| [WF-014](tickets/WF-014-sequence.md) | Run constrained keyboard sequences | Complete |
| [WF-015](tickets/WF-015-annotations.md) | Show control state and annotate targets | Complete |
| [WF-016](tickets/WF-016-app-scope.md) | Limit control to selected applications | Complete |
| [WF-017](tickets/WF-017-long-text.md) | Improve long text delivery | Complete |

## Verification and use

Each completed ticket links its verification procedure. See the [build and test instructions](README.md#build-and-validation), [capture comparison](references/observation-benchmark.md#after-event-driven-frame-wakeups) and [scripted task measurements](references/task-benchmark.md). The task results measure scripted desktop operation. They do not estimate model success rates.

The [usage guide](../../skills/wayfire-computer-use/references/usage.md) covers the optional Wayfire plugin for takeover and action scope. Physical-device takeover still needs a hardware trial. Action scope leaves output capture unchanged, and the optional overlay can appear in screenshots.

## Outside the active queue

- Independent seats and nested desktops remain deferred. The [dual-seat experiment](tests/dual_seat/README.md) records the Chromium limitation.
- OCR, transformed or scaled output input and mid-session output switching remain excluded. Resizing a returned image does not change output geometry.
- Voice, model hosting, cross-platform ports and continuous remote video are outside this skill.
