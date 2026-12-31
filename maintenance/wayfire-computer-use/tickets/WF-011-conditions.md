# WF-011 · Wait for changes in windows, controls and pixels

Complete

## Problem

Readiness can mean a dialog closing, a selection changing or a progress indicator updating.

## Acceptance

- [x] Support closed windows, disappeared controls, visible accessible text, selected state and value changes. Scope queries to a verified identity.
- [x] Add region change against the pinned observation. Bound waits, distinguish missing services and ambiguity, allow cancellation and return a fresh image.
- [x] Test positive transitions and timeout without injecting input.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --conditions-test`.

The probe verified a closed window, hidden control, newly visible text,
selection, a changed slider value, regional pixel change, timeout and
stop cancellation. The MCP case compared a cropped, downsampled image
and returned a new full PNG. [Condition evidence](../references/evidence/conditions.json)
