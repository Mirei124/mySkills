# WF-007 · Crop and resize observations

Complete

## Problem

Small controls and unrelated pixels make full screenshots expensive.

## Acceptance

- [x] Offer explicit region and window crops plus optional downsampling. Return the original size, crop origin and scale. Document occlusion.
- [x] Map image points back to output pixels, reject invalid regions and stale window geometry, and preserve full-image defaults.
- [x] Verify round trips on a nonzero origin and a real control hit.

## Verification

Run `./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --image-view-test`.

Both callers returned downsampled PNGs from a nonzero origin and used their
image coordinates to click the expected GTK button. The CLI also verified
window crops, invalid bounds, stale geometry and ordinary full-image results.
[Probe results](../references/evidence/image-view.json)
