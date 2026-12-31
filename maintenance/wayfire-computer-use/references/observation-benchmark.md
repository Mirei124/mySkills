# Wayfire observation and click baseline

Run the benchmark from the repository root after installing the isolated fixture
dependencies and the MCP SDK version declared by the adapter.

```bash
cargo build --locked --release --manifest-path skills/wayfire-computer-use/Cargo.toml
./.venv/bin/python maintenance/wayfire-computer-use/tests/probe_rust_isolated.py --multi-output --benchmark 24 --profile release
```

The harness reports a private directory containing `observation-benchmark.json`.
The run uses a release build and a private, pixman-rendered Wayfire compositor.
Capture uses the second headless output at 1920 × 1080, scale 1 and normal
orientation, with the wlr Portal set to a maximum of 30 FPS. CLI and MCP each
start a new owner on the same output and GTK fixture. The static workload
redraws identical pixels every 100 ms. The changing workload updates a GTK label
every 100 ms. Both workloads disable the blinking entry caret. Each run
alternates observing and clicking the same point in the entry. The report
contains three warmups per operation followed by 24 timed samples per operation
in each caller/workload combination. Start, attach and stop are outside timed
samples. Each successful call consumes the newly returned PNG before the next request.

## Boundaries

- **End to end** starts immediately before preparing the caller request. It ends
  after the CLI child exits, its response is parsed and the client reads the
  PNG, or after the MCP stdio client reads and parses the response and decodes
  the inline PNG. Timings exclude hash calculation, statistics and storage checks.
- **Fresh frame** measures the owner worker's capture wait, including its polling
  interval. **PNG write** measures encoding and writing the PNG file. It does
  not include a storage flush to durable media.
- **Adapter action CLI** covers the Python adapter's action subprocess through
  parsing its stdout. **Adapter status CLI** measures the additional status call
  used by `wayfire_observe`. **Adapter image** covers file read and base64 image
  construction. **MCP remainder** subtracts these stages and client image decoding
  from the same call's end-to-end time. It includes remaining Python, SDK, JSON
  serialization, stdio and client transport overhead. Percentiles are computed
  independently for each stage.
- **PNG bytes** measures the file. **Wire response bytes** counts the complete
  newline-delimited response, including metadata and timing fields. The CLI
  returns the PNG path in its JSON. The MCP response includes the PNG bytes
  encoded as base64.
- **Session storage** counts the image files and their logical sizes before
  warmup, after the last sample and after stop. Values exclude filesystem
  block padding, Portal logs, in-memory cache entries and model latency.
- **P95** uses nearest rank. The fixture exercises label damage on a mostly
  static desktop and captures local stdio transport through a small client.

## Results from 2026-12-31

Measured on an AMD Ryzen 5 4600H running Linux 7.3.1-1-cachyos x86-64. The
build used Rust 1.96.1, Wayfire caf7571f, PipeWire 1.6.12, xdg-desktop-portal-wlr
0.8.4, GTK 3.24.52 and MCP SDK 1.30.0. The release binary SHA-256 was
`dedd5b74cf6055fdf9f359ff593e0c24affcaf4e195ba88c05a3cc03a5ee72c8`.
The [raw report](evidence/observation-benchmark-2026-12-31.json) contains all samples.

All 192 measured calls and 24 warmup calls succeeded. Each cell gives median / P95
in milliseconds, except the last two columns, which give bytes.

| Workload | Caller | Call | End to end | Fresh frame | PNG write | PNG bytes | Wire response bytes |
|---|---|---|---:|---:|---:|---:|---:|
| static | CLI | observe | 99.91 / 106.81 | 75.95 / 81.46 | 17.96 / 19.89 | 19,849 / 19,849 | 574 / 583 |
| static | CLI | click | 96.32 / 108.17 | 20.22 / 30.53 | 18.18 / 19.99 | 19,849 / 19,849 | 573 / 582 |
| static | MCP | observe | 98.94 / 107.96 | 70.87 / 81.00 | 18.03 / 19.81 | 19,849 / 19,849 | 27,359 / 27,368 |
| static | MCP | click | 101.03 / 108.32 | 25.40 / 30.49 | 18.19 / 19.53 | 19,849 / 19,849 | 27,324 / 27,334 |
| changing | CLI | observe | 95.98 / 107.41 | 71.23 / 81.33 | 18.68 / 20.01 | 19,985 / 20,121 | 574 / 583 |
| changing | CLI | click | 97.78 / 107.86 | 20.44 / 30.58 | 18.28 / 20.61 | 20,031 / 20,129 | 573 / 582 |
| changing | MCP | observe | 100.09 / 110.92 | 70.97 / 81.00 | 18.91 / 20.60 | 20,040 / 20,175 | 27,611 / 27,786 |
| changing | MCP | click | 96.95 / 108.10 | 20.20 / 30.48 | 18.29 / 20.43 | 20,093 / 20,172 | 27,648 / 27,751 |

MCP adapter stages in milliseconds, given as median / P95.

| Workload | Call | Action CLI | Status CLI | Adapter image | Client image | MCP remainder |
|---|---|---:|---:|---:|---:|---:|
| static | observe | 94.96 / 104.14 | 2.91 / 3.37 | 0.13 / 0.18 | 0.06 / 0.14 | 0.99 / 1.29 |
| static | click | 99.67 / 107.18 | 0.00 / 0.00 | 0.16 / 0.20 | 0.06 / 0.13 | 1.04 / 1.31 |
| changing | observe | 95.65 / 106.81 | 2.91 / 3.47 | 0.12 / 0.18 | 0.06 / 0.14 | 0.98 / 1.15 |
| changing | click | 95.76 / 106.94 | 0.00 / 0.00 | 0.16 / 0.18 | 0.06 / 0.09 | 1.01 / 1.13 |

Session image growth includes the timed calls and warmups. Each session
started with one PNG and contained no PNG files after stop.

| Workload | Caller | Added PNGs | Added bytes | Distinct timed PNGs |
|---|---|---:|---:|---:|
| static | CLI | 54 | 1,071,846 | 1 |
| static | MCP | 54 | 1,071,846 | 1 |
| changing | CLI | 54 | 1,079,853 | 48 |
| changing | MCP | 54 | 1,081,327 | 48 |

## Recommendation

Investigate fresh-frame cadence first for observation latency. It dominated
observations in both callers. Click latency also includes the worker’s fixed
50 ms settling delay and should be measured separately if that delay is
revisited. In this workload, PNG writing cost far more time than MCP image
construction and stdio. Keep the current PNG and transport while testing a
broader scene mix if response size or session storage becomes a priority.
One low-entropy, local GTK fixture and 24 samples per cell cannot establish
latency targets for other workloads.

## After event-driven frame wakeups

WF-009 replaced 10 ms polling with producer notifications and kept the same
timestamp and exact lossless pixel checks. The release comparison used the
same output, fixtures, warmups and sample counts as WF-004. All 192 measured
calls and 24 warmups succeeded. The static workload produced one unique PNG
per caller and the changing workload produced 48 per caller across both
operations. The [comparison samples](evidence/observation-benchmark-after-wakeups.json)
include the release binary hash.

Each cell gives median / P95 in milliseconds.

| Workload | Caller | Call | Wait before | Wait after | End to end before | End to end after |
|---|---|---|---:|---:|---:|---:|
| static | CLI | observe | 75.95 / 81.46 | 76.24 / 77.12 | 99.91 / 106.81 | 100.12 / 101.70 |
| static | CLI | click | 20.22 / 30.53 | 25.08 / 26.23 | 96.32 / 108.17 | 100.23 / 101.56 |
| static | MCP | observe | 70.87 / 81.00 | 72.40 / 73.61 | 98.94 / 107.96 | 100.62 / 101.59 |
| static | MCP | click | 25.40 / 30.49 | 23.71 / 24.88 | 101.03 / 108.32 | 99.82 / 101.16 |
| changing | CLI | observe | 71.23 / 81.33 | 75.67 / 77.73 | 95.98 / 107.41 | 100.12 / 101.12 |
| changing | CLI | click | 20.44 / 30.58 | 24.82 / 27.33 | 97.78 / 107.86 | 100.49 / 104.74 |
| changing | MCP | observe | 70.97 / 81.00 | 71.60 / 72.42 | 100.09 / 110.92 | 99.87 / 101.19 |
| changing | MCP | click | 20.20 / 30.48 | 23.92 / 25.46 | 96.95 / 108.10 | 100.51 / 101.96 |

Fresh-frame P95 fell by 3.60–8.58 ms for observation and 3.25–5.61 ms
for click-to-image. Median latency moved in both directions. The comparison
measures the observed tail improvement on these fixtures. It does not establish
a universal latency target. PNG encoding and transport stayed the same.
