# WF-014 · Run constrained keyboard sequences

Complete

## Problem

Predictable shortcuts incur repeated model round trips.

## Acceptance

- [x] Provide explicit bounded sequences of safe keyboard operations with a verified target, per-step checks, cancellation and partial execution reporting.
- [x] Keep single actions unchanged. Stop on uncertainty, require fresh observation after completion, and deduplicate a replay.
- [x] Test success, focus loss and rejected unsafe operations.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --sequence-test`.

The private CLI and MCP probes completed selection and replacement with two
chords. The CLI probe rejected a missing target and submission, deletion, close,
save, copy and paste chords, deduplicated an exact replay, and detected an external focus switch
during a wait. The owner reported one completed step, invalidated the
observation and sent nothing to the other window.
[Sequence evidence](../references/evidence/sequence.json)
