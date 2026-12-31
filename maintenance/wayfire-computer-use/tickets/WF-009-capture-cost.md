# WF-009 · Reduce capture latency and bound image storage

Complete

## Problem

The baseline shows frame waiting dominates observation and stored images grow per session.

## Acceptance

- [x] Measure a concrete capture or PNG improvement against WF-004. Preserve timestamp freshness and pixel accuracy.
- [x] Offer a bounded storage policy without breaking default paths or replaying side effects. Explain replay and cleanup behavior.
- [x] Compare matching fixtures, verify memory or disk limits and stop cleanup.

## Verification

Run the [matched release comparison](../references/observation-benchmark.md#after-event-driven-frame-wakeups) and
`./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --retention-test`.

The release comparison measured lower P95 frame waits across all eight
caller, workload and operation combinations. Median changes were mixed.
The private retention test verified bounds of one or two image files,
cleanup, conflicting attachment options and replay without repeating text.
[Retention evidence](../references/evidence/image-retention.json)
