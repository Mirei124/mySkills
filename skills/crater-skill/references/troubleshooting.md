# Troubleshooting

Start with the exit code and the JSON error line on stderr.

| Exit | Meaning | Next step |
|---|---|---|
| 0 | success | — |
| 2 | usage/config | fix flags, `CRATER_URL`, or the spec file |
| 3 | auth | refresh `CRATER_TOKEN`, or set username/password |
| 4 | not found | wrong job name or purged record |
| 5 | API error | read `error.message`; also used for "no pods yet" and for a stop/delete that did not converge |
| 6 | safety gate | review the action with the user, then rerun with `--yes` |
| 7 | network | check `CRATER_URL`, VPN, TLS (`--insecure` only if the lab uses a self-signed cert) |

## Authentication

**`Invalid token` / HTTP 401 / code 40102.** The access token expires after about an
hour. Get a fresh token from the browser session or re-export `CRATER_TOKEN`. If
`CRATER_USERNAME` and `CRATER_PASSWORD` are set, the client logs in again
automatically. Do not paste tokens into commands, files, logs or chat.

**`No Crater token available`.** Neither `CRATER_TOKEN` nor the username/password pair
is set. Ask the user to provide one; never guess credentials.

**Login rejected.** Check `crater.py auth mode`: `enableNormalLogin` covers local
accounts, `enableLdap` covers directory accounts. The `auth` field must match.

## Job is not starting

1. `crater.py jobs get <job> --events` — read `Warning` events first.
2. `crater.py jobs list --search <job>` — confirm the status.
3. `crater.py resources` and `crater.py nodes` — check free GPUs (`gpuFree`) and
   per-job caps (`amountSingleMax`).
4. `crater.py quota` — check the current allocation and running-job usage.

Status meanings:

| Status | Meaning |
|---|---|
| `Prequeue` / `Pending` | waiting for quota/queue admission |
| `Inqueue` | queued, waiting for a node with enough resources |
| `Starting` | node assigned; pulling image / starting containers |
| `Running` | running |
| `Restarting` | pod restart in progress |
| `Completed` | finished successfully |
| `Failed` | failed; inspect events and pod termination state |
| `Deleted` | stopped manually; resources released, metadata kept |
| `Freed` | auto-released after being held unused |
| `Preempted` | preempted by higher-priority work |

Common causes of a long `Inqueue`:

* **No free GPU of the requested type.** Request a smaller count, a half card, or wait.
  The UI's 空闲资源查询 / Idle resources page is the quickest sanity check.
* **Per-job cap exceeded.** `amountSingleMax` is 8 on the test cluster; a 16-GPU request
  will never schedule.
* **Node selector too narrow.** A whitelist with one busy node blocks the job.
* **CPU/memory too large for any single node.** Check `nodes` capacity.
* **Queue/account mismatch.** Jobs are billed and queued under the current account;
  switch accounts if the user meant another project.

## Image pull failures

Symptoms: `Starting` for a long time; events contain `Failed to pull image`,
`ErrImagePull`, `ImagePullBackOff` or `401 Unauthorized`.

Check the image link exactly (`crater.py images list`), the architecture
(`linux/amd64` vs `linux/arm64`), and whether the registry requires credentials.
Private images must be imported into the platform registry or shared with the account.
A wrong tag fails the same way as a missing image. Re-run with a known-good image to
isolate the problem.

## Out of memory

Two different failures:

* **Container OOMKilled** — pod restarts or `Failed`; `detail.terminatedStates` shows
  `OOMKilled`; events mention memory. Increase `memory` and resubmit.
* **CUDA out of memory** — the pod stays alive but the log says
  `torch.cuda.OutOfMemoryError`. Reduce batch size / sequence length, use gradient
  accumulation, or request more GPU memory (full card instead of half card).

GPU memory on a half card is 12 GB on the RTX 4090 and 36 GB on the RTX PRO 5000.
Do not assume a full card.

## Quota and storage

* `context/quota` may only report `allocated`; `guarantee` and `capability` can be
  `null`. `context/resource-limit-check` can be disabled. Treat these as advisory and
  confirm with the user rather than promising a numeric limit.
* `storage/my-quota` returning `50005` means storage quota is disabled, not that the
  job is invalid. The scripts do not call it during creation.
* Jobs that mount shared storage can fail creation when the quota query fails. If the
  mount is optional, retry without mounts to isolate the problem; if outputs matter,
  arrange them under the home mount explicitly.

## Runtime limits

* A Jupyter job queued more than **5 minutes** without resources is auto-cancelled.
* A GPU job idle at 0 % utilisation gets a warning after ~2 hours and is released
  after ~30 more minutes.
* A job running longer than **4 days** is warned and then released unless an admin
  locks it. Ask an admin before long runs.
* CPU-only jobs do not have the GPU reclaim rule, but still obey account policy.

## Logs

**Empty log.** A `sleep`-only job produces no output. Confirm the pod exists, the
container name is right (`custom` for batch jobs), and the job actually wrote to
stdout/stderr. Logs are not persisted after the pod is gone.

**`job has no pods yet`.** The job is queued, stopped, or its pods were cleaned up.
Wait, or check `jobs get` for status and events.

**Wrong job.** Display names may repeat. Use the cluster `jobName` (`sg-…`, `jpt-…`,
`vsc-…`) when the display name is ambiguous.

## Clone / resubmit

`job has no stored form template` means the job was created through the API with
`"template": ""`. There is nothing to clone. Keep the original spec file, or recreate
the job from the UI once so it stores a template.

There is no in-place restart endpoint. Resubmitting creates a new job with a new
`jobName` and a new billing record.

## Delete

* First DELETE on a running job is a **stop**; the row remains as `Deleted`.
  The scripts issue a second DELETE to purge the record.
* `record not found` from a second DELETE means the record is already gone — treat it
  as success.
* Deleting someone else's job requires admin permission. Never do it without explicit
  user instruction.

## Time and display

Timestamps are UTC (`2026-12-02T06:47:28Z`); the UI renders them in the local time
zone. A job that looks "created in the future" is usually a timezone conversion, not
a bug.
