# WF-017 · Improve long text delivery

Complete

## Problem

Native keymap delays can exceed the action deadline for large text.

## Acceptance

- [x] Provide actionable preflight timing and an explicit efficient paste path for large or supplementary text. Never replace the clipboard without caller authorization.
- [x] Keep existing native behavior available, document terminal shortcuts and report partial execution without automatic retry.
- [x] Verify long UTF-8 delivery, clipboard refusal and timing guidance.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --long-text-test`.

The isolated probe verified native timing guidance, payload-limit errors
and an unchanged clipboard after an unauthorized native request. An
explicit clipboard action delivered all 12,608 code points
over CLI in 0.84 seconds. The MCP case delivered
12,617 code points. Both included supplementary Unicode.
[Text evidence](../references/evidence/long-text.json)
