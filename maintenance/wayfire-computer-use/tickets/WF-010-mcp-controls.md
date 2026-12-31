# WF-010 · Complete MCP management and action contracts

Complete

## Problem

MCP callers lack diagnostics, recovery controls and explicit retries.

## Acceptance

- [x] Expose doctor, status, capabilities and session-bound release_all without changing ownership.
- [x] Provide structured action schemas and opt-in request replay with conflicts, stale sessions and lost replies handled safely.
- [x] Check discovery and duplicate requests across two clients.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --ui-test --mcp-test`.

Two private clients verified management discovery and strict action variants.
The probe discarded the original reply and retrieved the same saved result
from both clients. It verified that text arrived once, historical images
were marked stale, conflicting content failed, and obsolete pins were
rejected. [Replay evidence](../references/evidence/mcp-replay.json)
