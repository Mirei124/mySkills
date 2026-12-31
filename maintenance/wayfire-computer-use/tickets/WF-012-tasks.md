# WF-012 · Measure desktop task completion

Complete

## Problem

Per-call timing misses multi-step failures and recovery.

## Acceptance

- [x] Run reproducible isolated tasks covering editing and saving, window switching and delayed controls. Include file manager, Chromium and Electron scenarios where available.
- [x] Report success, calls, images, elapsed time, wrong targets, failures and recovery. Distinguish scripted from model-driven results and skipped scenarios.
- [x] Publish a repeatable command and measured results under maintenance.

## Verification

The [scripted task benchmark](../references/task-benchmark.md) records the
reproduction command and six successful isolated tasks. It includes both
CLI and MCP editing and saving, focus-loss recovery, Dolphin navigation,
Chromium and Electron local forms. It reports measured calls, images, time,
wrong targets and recovery without making model performance claims.
