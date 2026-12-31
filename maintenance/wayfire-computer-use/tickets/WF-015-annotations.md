# WF-015 · Show control state and annotate targets

Complete

## Problem

Users want to follow the intended action or receive visual guidance.

## Acceptance

- [x] Provide optional visible state and target annotations, including a guidance mode that sends no input.
- [x] Avoid intercepting input, clean up on cancellation and explain any capture visibility limits.
- [x] Verify rendering and dismissal in isolation and preserve ordinary headless operation.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --overlay-test`.

A real Wayfire layer-shell surface rendered a status badge and target
outline on the private output. The probe located the expected pixels in
Portal captures, clicked and typed through the layer without losing
keyboard focus, verified dismissal and cleanup, and confirmed the default
owner drew no layer. Guidance-only over MCP created zero input workers
and rejected focus and pointer input. [Overlay evidence](../references/evidence/overlay.json)
