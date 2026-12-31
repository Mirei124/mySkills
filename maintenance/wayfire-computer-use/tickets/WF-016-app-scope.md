# WF-016 · Limit control to selected applications

Complete

## Problem

Shared output selection alone cannot restrict which application receives input.

## Acceptance

- [x] Offer explicit application or window scope with verified identity and output checks. Fail closed for actions whose target cannot be established.
- [x] Apply to CLI and MCP including focus, shortcuts, pointer and sequence paths. Document capture privacy and focus race limits.
- [x] Test allowed and rejected targets across two windows.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --scope-test`.

Two private GTK windows had different app IDs. The production Wayfire
integration verified the actual keyboard node and pointer hit. The CLI
probe exercised a window rule, refused an unrelated focus request, click,
cross-window drag and background point, then rejected keyboard input
after external focus loss. It confirmed an allowed sequence and recovered
focus. MCP exercised an app-ID rule and allowed input.
[Scope evidence](../references/evidence/scope.json)

This scopes simulated input and focus requests. The capture still covers
the whole selected output. App IDs and compositor input routing can change
and are not an application sandbox.
