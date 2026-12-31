# WF-004 · Measure Wayfire observation latency and size

Complete · P1

## Problem

Measure where time and bytes accumulate before changing image formats, transport or storage.

## Acceptance

- [x] Provide a repeatable isolated benchmark for observation and click-to-image over CLI and MCP. Record build, resolution, workload, warmup, sample counts, failures and timing boundaries.
- [x] Report median and P95 for end-to-end latency and measurable stages including fresh frame wait, PNG encoding and adapter overhead. Record PNG bytes, MCP payload size and session storage growth.
- [x] Publish reproducible results and a recommendation under maintenance/wayfire-computer-use. Keep model latency separate and avoid unmeasured performance thresholds.

## First check

Run the same static and changing fixtures through both callers at the same resolution.

## Relevant code

- [src/capture.rs](../../../skills/wayfire-computer-use/src/capture.rs)
- [src/session.rs](../../../skills/wayfire-computer-use/src/session.rs)
- [mcp_server.py](../../../skills/wayfire-computer-use/mcp_server.py)

## Validation

The private release baseline completed 24 samples per operation, caller and
workload without failures. It records latency by stage, wire sizes, session
image growth and cleanup, and the measured basis for the recommendation.
[Results and reproduction command](../references/observation-benchmark.md)
