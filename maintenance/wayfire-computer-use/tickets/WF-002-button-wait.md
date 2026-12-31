# WF-002 · Wait for an accessible control to become ready

Complete · P1

## Problem

Window mapping and identical full frames cannot establish that a button is ready. Unrelated animations can prevent stability.

## Acceptance

- [x] Wait for one button in a specified window to be present or enabled via AT-SPI. Distinguish duplicate matches, window replacement and unavailable accessibility from timeout.
- [x] Reuse the role and exact name matching of `ui find`. Document how AT-SPI states determine readiness. Test a delayed button, a disabled button, duplicate matches, cancellation and a timeout shorter than one UI query.
- [x] Apply one deadline across all polls and capture. Allow stop, send no input and return a fresh observation on success over CLI and MCP. Preserve existing window waits and full-frame stability checks. Regional stability is tracked separately in WF-005.

## First check

Extend a private GTK fixture with a Save button that appears disabled and becomes enabled later.

## Relevant code

- [src/ui.rs](../../../skills/wayfire-computer-use/src/ui.rs)
- [src/capture.rs](../../../skills/wayfire-computer-use/src/capture.rs)
- [src/session.rs](../../../skills/wayfire-computer-use/src/session.rs)

## Validation

The private GTK probe verified a delayed disabled button, later enablement,
a 1 ms deadline, duplicate matches, a window closing during polling, a PID
mismatch, cancellation, and new images from CLI and MCP.
[Probe results](../references/evidence/button-wait.json)
[Cancellation](../references/evidence/button-wait-cancelled.json)

A separate private run without the accessibility service verified
`ATSPI_BUS_UNAVAILABLE`. [Probe results](../references/evidence/focus-guard.json)
