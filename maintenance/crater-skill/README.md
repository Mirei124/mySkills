# crater-skill maintenance

Installation payload: [`skills/crater-skill`](../../skills/crater-skill/SKILL.md).

The `research/*.md` files are raw source analysis written before live testing. Where
they disagree with `skills/crater-skill/references/api.md`, the latter
(live-verified) wins.

## What was verified

Live verification on 2026-12-02 against the lab Crater instance
(`appVersion 1.4.2+dev.2.g360dff29`, commit `360dff29`), using the installed skill
scripts and the platform's normal login. No credentials or internal addresses are
recorded here.

| Scenario | Command | Result |
|---|---|---|
| Auth and context | `crater.py auth check` | user, account (`queue=default`), version returned |
| Quota and usage | `crater.py quota` | allocation, running jobs, GPU resource (`nvidia.com/gpu`, total 16, cap 8) |
| Inventory | `crater.py images list`, `datasets`, `files`, `nodes`, `resources` | 1 public image, 0 datasets, `user`/`public` roots, 3 nodes, per-node GPU product |
| Create (safety gate) | `jobs create --file spec.json` without `--yes` | exit 6, no job created |
| Create custom job | `jobs create --yes` (1 CPU / 2 GiB / 0 GPU) | job created, `Running`, jobName returned |
| Create via browser | UI `提交作业` | `POST /api/v1/vcjobs/training` 200; payload shape confirmed from the stored form template |
| List / filter | `jobs list --status Running --type custom` | only Running rows |
| Detail / events | `jobs get <job> --events` | status `Running`, 4 events, no warnings |
| Logs | `jobs logs <job>` | base64 decoded to `CRATER_LOG_TEST_OK` |
| Stop | `jobs stop <job> --yes` | status `Deleted`, pods gone |
| Delete / purge | `jobs delete <job> --yes` | record purged (`get` → exit 4) |
| SSH | `jobs ssh <job>` | returned ip:port for the running job |
| Snapshot (dry run) | `jobs snapshot <job> --dry-run` | target verified; no image was built |
| Clone source | `jobs create` with a stored template | `Running` |
| Resubmit | `jobs resubmit <job> --name copy --yes` | second job created with a new jobName |
| Stop guard | `jobs stop` on a `Completed` job | exit 2, record untouched |
| Cleanup | stop + delete all test jobs | only pre-existing user jobs remained |

All test jobs used 1 CPU / 2 GiB and no GPU except one accidental half-card request
created while capturing the UI payload; it was deleted immediately after capture.
Final state: no skill-created jobs remained.

## Behaviour discovered during testing

These contradicted the public source and are documented in
[`references/api.md`](../../skills/crater-skill/references/api.md#9-deployment-drift-source-vs-tested-instance):

* The deployed list endpoint filters on `status`, not `phase` (`phase` is ignored).
  The CLI sends `status`.
* `POST /vcjobs/training` returns the full Volcano Job and therefore the generated
  `jobName`; the checked-out handlers do the same. The client still falls back to a
  list search if a deployment returns `data: null`.
* `DELETE` on a running job stops it and keeps the row; a second `DELETE` purges it.
  On a completed job the first `DELETE` purges, and the retry returns
  `code 99999 / record not found`.
* API-created jobs with `"template": ""` cannot be cloned; `jobs resubmit` explains
  this instead of crashing.
* `storage/my-quota` returns `50005` because storage quota is disabled on this
  deployment (`quota_enabled:false`).
* The account quota object is `{}` and `context/quota` only reports `allocated`;
  `resource-limit-check` is disabled. Quota output is advisory.
* The half-card job created through the UI reported
  `nvidia.com/gpu=1`, `nvidia.com/gpumem=12k`, `nvidia.com/gpucores=50`.
* UI model cards (RTX PRO 5000 / RTX 4090) and image builds were not reproduced
  through the API; the UI remains authoritative for those.

## Review fixes

An independent review found one high-severity issue and several medium/low ones; all
were addressed:

* `gpuFree` now subtracts the node's `used` GPU count from `allocatable` instead of
  treating `allocatable` as free.
* The `--token` CLI flag was removed; only `CRATER_TOKEN` is read.
* `stop` / `delete` now fail with exit 5 if the job never reaches a terminal state or
  the record is not purged, instead of reporting success.
* Argparse errors now return the same JSON error envelope with exit 2, and `--sort`
  documents the `--sort=-createdAt` form.
* Missing-token errors are no longer rewritten as "rejected token"; exit-code docs
  match the code.
* Negative GPU counts are rejected; RDMA is preserved when resubmitting a template.
* Fixed an argparse destination collision where `jobs create --command` overwrote the
  top-level subcommand label in the JSON output.
* Distributed (`pytorch`/`tensorflow`) tasks now inherit the top-level resource/image
  and receive the default `/home/<user>` working directory; a missing image/directory
  is a usage error before any HTTP call.
* A quota-read failure after a successful create/resubmit is attached as
  `quota.error` instead of turning the command into exit 3/5.
* Scripts are executable (`crater.py` 0755) and the library is 0644.

## Offline tests

```bash
python3 -m unittest discover -s maintenance/crater-skill/tests -v
```

17 tests cover spec → API payload conversion (defaults, GPU/vGPU, mounts, env, node
selectors, Jupyter shape, name limit, negative GPU, RDMA), template → spec → payload
round-trip, the CLI parser, and a local HTTP stub that verifies the Bearer header and
create payload (including the Bearer header) without touching the platform. Distributed
tasks are checked for their default working directory.

## Manual live test recipe

Use a disposable spec and minimal resources:

```bash
export CRATER_URL=...  CRATER_TOKEN=...
CLI=skills/crater-skill/scripts/crater.py
python3 "$CLI" jobs create --file smoke.json --dry-run
python3 "$CLI" jobs create --file smoke.json --yes
python3 "$CLI" jobs list --search smoke
python3 "$CLI" jobs logs <jobName>
python3 "$CLI" jobs stop <jobName> --yes
python3 "$CLI" jobs delete <jobName> --yes
```

The smoke job should run `echo CRATER_LOG_TEST_OK; sleep 60` with 1 CPU / 2 GiB and
no GPU. Confirm the log before stopping, and confirm the record is purged afterward.
