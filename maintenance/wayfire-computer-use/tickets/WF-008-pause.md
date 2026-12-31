# WF-008 · Pause and resume a session

Complete

## Problem

Users need to interrupt input without repeating Portal setup.

## Acceptance

- [x] Pause bypasses the queue, releases held input, invalidates observations and prevents writes. Keep stop and cleanup available.
- [x] Resume explicitly with a fresh screenshot and no replay. Provide a Wayfire emergency stop binding example.
- [x] Interrupt typing or dragging and verify paused rejection and resumed input.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --pause-test`.

The private CLI probe paused midway through uppercase typing, settled with
a partial string, rejected input while paused, and resumed the same owner
with a fresh image and lowercase input. It verified stale-scene and
wrong-session rejection and cleanup from the paused state. The MCP probe
paused, resumed with a PNG and then typed through the same session.
[Probe results](../references/evidence/pause-resume.json)
