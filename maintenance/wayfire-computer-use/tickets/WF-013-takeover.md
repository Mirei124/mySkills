# WF-013 · Pause on verified physical input

Complete

## Problem

Users need to reclaim the shared cursor during automation.

## Acceptance

- [x] Add opt-in physical input detection with explicit capability reporting. Distinguish synthetic input, handle unknown sources conservatively and avoid privileged device access.
- [x] Reuse pause and release. Keep the base installation independent of optional Wayfire integration.
- [x] Test source classification, interruption and no self-trigger. Record hardware limitations.

## Verification

Run the isolated harness with `--multi-output --takeover-test enabled`
and `--multi-output --takeover-test unavailable`.

The private compositor classified native virtual pointer and keyboard input
without self-triggering. A temporary test build injected source counters to
exercise interruption, conservative pause for unknown sources and MCP
resume. A separate run verified startup refusal without the plugin. Physical
hardware and host configuration were outside the test.
[Enabled probe](../references/evidence/takeover.json)
[Unavailable probe](../references/evidence/takeover-unavailable.json)
