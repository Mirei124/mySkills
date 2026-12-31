# WF-003 · Expose Wayfire window management through MCP

Complete · P1

## Problem

MCP callers can inspect a window by ID but cannot list, wait for or focus windows through the adapter.

## Acceptance

- [x] Expose CLI list, wait and verified focus with typed arguments. Preserve PID checks, output binding, timeouts and session identity.
- [x] Read-only calls preserve the observation. A possibly executed focus request invalidates it even on timeout. Return a fresh image on success and require a new observation after uncertain results. Keep stop available during pending calls.
- [x] Extend the two-client MCP probe for successful focus, stale observations, wrong output and uncertain focus. Update tool discovery and usage examples. Reuse the existing CLI operations.

## First check

Extend the tool inventory in maintenance/wayfire-computer-use/tests/mcp_client_probe.py.

## Relevant code

- [mcp_server.py](../../../skills/wayfire-computer-use/mcp_server.py)
- [src/toplevel.rs](../../../skills/wayfire-computer-use/src/toplevel.rs)

## Validation

Two stdio clients on private Wayfire exercised the tool inventory, listing,
waiting, verified focus, cross-output rejection, and observation invalidation.
Pausing the private capture producer after setup exercised a confirmed focus
request followed by capture timeout. Both clients required a new observation
before further input. Stop interrupted a pending window wait and text action.
[Probe results](../references/evidence/mcp-windows.json)
