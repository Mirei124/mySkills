# WF-005 · Wait for a selected screen region to settle

Complete · P1

## Problem

A blinking caret or video outside a dialog can keep the entire frame changing. Regional stability is a visual heuristic and cannot establish that a button is enabled.

## Acceptance

- [x] Accept an explicit rectangle in observation pixels. Reject empty, out-of-bounds or stale regions. Document the sampling rule and preserve existing full-frame behavior.
- [x] Count distinct fresh frames. Outside motion must not reset the count. Inside motion must reset it. A stalled stream must time out.
- [x] Verify cancellation and layout invalidation. Return a fresh full observation on success without sending input. Keep this independent of the button wait.

## First check

Animate a background next to a static dialog, then move the animation inside the rectangle.

## Relevant code

- [src/capture.rs](../../../skills/wayfire-computer-use/src/capture.rs)
- [src/action.rs](../../../skills/wayfire-computer-use/src/action.rs)
- [src/session.rs](../../../skills/wayfire-computer-use/src/session.rs)


## Verification

`./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --region-test`

The private GTK animation allowed regional success outside the moving label
over CLI and MCP. The region covering the label timed out, as did a paused
capture producer. The probe verified invalid bounds, stale observations,
stop cancellation, layout invalidation and a fresh full image on success.
[Probe results](../references/evidence/region-stability.json)
