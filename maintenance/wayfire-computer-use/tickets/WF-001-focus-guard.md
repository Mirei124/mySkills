# WF-001 · Guard Wayfire keyboard input against focus changes

Complete · P0

## Problem

A user can switch windows without changing the observation ID or output layout. Protect targeted typing, paste and shortcuts on a shared desktop. For example, a chat window can receive text intended for an editor.

## Acceptance

- [x] An opt-in target binds the window ID, PID when known and selected output to the observed context. Recheck focus before sending input or changing the clipboard. Refuse ambiguous or unavailable targets without refocusing. Keep the guard available to both CLI and MCP callers.
- [x] Invalidate stale observations and report whether input may have started. Interrupt a long action on detected focus loss, release held keys and never retry. Document the remaining race between checking and delivery.
- [x] Cover external focus changes before and during typing in two isolated windows, a successful guarded action and unchanged legacy input including clicks that intentionally change focus. Verify that rejected paste leaves the clipboard unchanged.

## First check

Reproduce a focus switch outside the owner between observation and typing.

## Relevant code

- [src/session.rs](../../../skills/wayfire-computer-use/src/session.rs)
- [src/toplevel.rs](../../../skills/wayfire-computer-use/src/toplevel.rs)
- [src/execute.rs](../../../skills/wayfire-computer-use/src/execute.rs)

## Validation

The isolated two-window guard probe verified successful guarded text and
shortcuts, stale observation rejection, preserved clipboard contents after
a focus change, interruption during long native typing, exact-request
deduplication, and legacy click-to-focus followed by unguarded typing.
[Probe results](../references/evidence/focus-guard.json)

The guard samples verified Wayfire focus before delivery. A focus change
between a check and a Wayland event remains possible.
