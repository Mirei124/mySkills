# WF-006 · Observe a window and click a verified element

Complete

## Problem

Agents currently join screenshots and accessibility results manually.

## Acceptance

- [x] Return a fresh PNG, window identity, focus and bounded AT-SPI controls with observation-local references over CLI and MCP.
- [x] Resolve a reference again before simulated click. Reject stale, ambiguous, moved, disabled or off-output controls and verify ordinary coordinate input still works.
- [x] Exercise a named GTK button and an invalidated reference.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --element-test`.

The probe clicked a named GTK button through both callers and verified stale
observations, invalidated references, disabled and moved controls, duplicate
visible matches, and ordinary coordinate clicks.
[Probe results](../references/evidence/element-observation.json)

The reference checks the control's current accessibility identity and bounds.
Popups and overlays may still cover it, and changes between validation and
event delivery remain possible.
