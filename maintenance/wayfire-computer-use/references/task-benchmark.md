# Scripted Wayfire task benchmark

Run from the repository root using the same private harness and dependencies
as the [other isolated probes](../README.md#build-and-validation). The
benchmark uses a debug build and an MCP SDK installation for the MCP scenario.

```bash
cargo build --locked --manifest-path skills/wayfire-computer-use/Cargo.toml
./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --task-test
```

The harness creates a 1920 × 1080 second headless output, dedicated GTK test
windows, a disposable Dolphin directory, and local Chromium and Electron
forms with fresh application profiles. Existing desktop windows, files and
profiles are outside the test. The script checks saved file contents, target
window identity, visible titles and fixture input state. The MCP and CLI
editing scenarios use the same GTK application and readiness transition.

Elapsed time covers starting each scenario and cleaning up its owner and
application where applicable. Calls include tool or CLI calls such as
start, stop, inspect, focus and act. Direct fixture orchestration calls are
outside the call count. The report counts returned images and observed
wrong targets. It records unavailable applications as skipped and launched
applications that fail as failures. It records no model calls or model
latency. The script supplies known fixture coordinates and checks results
programmatically, so this benchmark does not measure visual interpretation.

## Results from 2026-12-31

| Task | Caller | Result | Seconds | Calls | Images | Wrong targets | Recoveries |
|---|---|---|---:|---:|---:|---:|---:|
| GTK edit and delayed save | CLI | Passed | 8.056 | 8 | 7 | 0 | 0 |
| GTK edit and delayed save | MCP | Passed | 7.563 | 8 | 7 | 0 | 0 |
| GTK window switching | CLI | Passed | 7.652 | 8 | 6 | 0 | 1 |
| Dolphin folder navigation | CLI | Passed | 5.611 | 7 | 5 | 0 | 0 |
| Chromium local form | CLI | Passed | 5.338 | 9 | 5 | 0 | 0 |
| Electron local form | CLI | Passed | 5.141 | 9 | 5 | 0 | 0 |

All six tasks completed, with 49 calls and 35 images. The switching script
deliberately moved focus outside the owner, verified that guarded typing was
rejected without reaching the wrong editor, and recovered by focusing the
original target and viewing a newly captured result. This was the only
expected error. No scenarios failed or were skipped. [Raw traces](evidence/task-benchmark.json)
