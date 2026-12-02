---
name: crater-skill
description: Operate the RAIDS Lab Crater GPU cluster (Kubernetes + Volcano) through its REST API. Create, inspect, log, stop, delete, clone and resubmit interactive (Jupyter / Web IDE), batch and training jobs; check quotas, images, datasets, files and node/GPU availability; build images and use the UI as a fallback. Trigger this whenever the user mentions Crater, the lab GPU cluster, submitting or checking a training/experiment job, a job stuck Pending/Inqueue, GPU quota or idle GPUs, or asks to stop/delete/re-run something on the cluster — even if they do not say "Crater" explicitly.
---

# Crater

Crater is a Kubernetes GPU-cluster platform (Volcano scheduling, accounts act as
queues). This skill wraps its REST API so you can create and manage jobs without
rediscovering the endpoints. The scripts are Python 3.8+ standard library only.

## Setup

Ask the user for the platform base URL and an access token. Never hard-code either,
and never print the token.

```bash
export CRATER_URL="https://crater.example.org"   # no trailing /api
export CRATER_TOKEN="<access token>"
```

Optional password login (token is obtained per invocation, kept in memory only):

```bash
export CRATER_USERNAME="..."
export CRATER_PASSWORD="..."
# CRATER_AUTH_TYPE=normal (default) or ldap
```

Other knobs: `CRATER_INSECURE=1` for a self-signed lab certificate; `--url`,
`--insecure` and `--timeout` override per command. Tokens are never accepted on the
command line, so they cannot leak through shell history or the process list.

Verify before doing anything else:

```bash
python3 scripts/crater.py auth check
python3 scripts/crater.py quota
```

`auth check` prints the user, the current account (`queue`) and the platform version.
If it fails with exit 3, refresh the token or ask the user for credentials.

## Safety contract

These rules matter more than speed:

1. **Confirm before creating.** Run `jobs create --file <spec> --dry-run`. It prints the
   exact API payload plus current quota and usage. Show the resource request
   (CPU / memory / GPU / image / command / mounts) and the quota to the user, and get
   explicit approval. Only then rerun with `--yes`. The CLI refuses to create without
   `--yes`.
2. **Check quota and free GPUs first.** `quota` exposes current allocation and usage;
   `nodes` and `resources` show free GPUs per node and the per-job cap. Do not request
   a whole node or many GPUs "just in case".
3. **Destructive actions need explicit user confirmation.** Stop, delete, purge and
   resubmit all require `--yes`. Never run them against a job the user did not name.
4. **No bulk operations.** The API has no bulk delete. If the user asks for one, list
   the exact jobs first, confirm the list, then loop.
5. **Stay in the current account.** Jobs are billed and queued under the account in the
   token. Do not switch accounts to get around a quota.

## Quick start

Run these from the skill directory (`CLI=scripts/crater.py`):

```bash
CLI="scripts/crater.py"

python3 "$CLI" auth check
python3 "$CLI" quota
python3 "$CLI" jobs list --status Running --page-size 10
python3 "$CLI" images list
python3 "$CLI" jobs get <jobName>
python3 "$CLI" jobs logs <jobName> --tail 200
```

Every successful command prints one JSON object:

```json
{"ok": true, "command": "jobs", "data": {...}}
```

Failures print a readable line and a JSON object on stderr, with a meaningful exit
code (2 usage, 3 auth, 4 not found, 5 API, 6 safety, 7 network). `jobs logs` returns
the decoded log in `data.text`; `data.pod`, `data.container` and `data.namespace`
tell you where it came from.

## Creating a job

Write a spec file, dry-run it, confirm with the user, then create:

```json
{
  "name": "smoke-test",
  "type": "custom",
  "image": "registry.example.org/pytorch:2.4",
  "cpu": 1,
  "memory": 2,
  "gpu": 0,
  "command": "nvidia-smi; echo done",
  "working_dir": "/home/<user>",
  "mounts": [{"type": 1, "source": "user", "mountPath": "/home/<user>"}]
}
```

```bash
python3 "$CLI" jobs create --file job.json --dry-run
# show body + quota to the user, get approval
python3 "$CLI" jobs create --file job.json --yes
```

`type` selects the endpoint:

| Type | Endpoint | Use for |
|---|---|---|
| `custom` (default) | `POST /api/v1/vcjobs/training` | batch jobs, training scripts, inference |
| `jupyter` | `POST /api/v1/vcjobs/jupyter` | Jupyter Lab (no command field) |
| `webide` | `POST /api/v1/vcjobs/webide` | code-server / Web IDE |
| `pytorch` | `POST /api/v1/vcjobs/pytorch` | multi-node PyTorch (tasks array; untested) |
| `tensorflow` | `POST /api/v1/vcjobs/tensorflow` | multi-node TensorFlow (tasks array; untested) |

Use an image link returned by `crater.py images list`; the example above is a
placeholder. There is no automatic home mount through the API. Add the `user` mount
explicitly.
For `custom` jobs the server runs `shell -c command`; the default shell
`/crater-start.sh` is correct for platform images.

### Recipes

Single GPU:

```json
{"name": "train-1gpu", "type": "custom", "image": "registry.example.org/pytorch:2.4",
 "cpu": 8, "memory": 32, "gpu": 1, "command": "python train.py",
 "working_dir": "/home/<user>",
 "mounts": [{"type": 1, "source": "user", "mountPath": "/home/<user>"}]}
```

Multi-GPU on one node: same spec with `"gpu": 4` and
`"command": "torchrun --standalone --nproc_per_node=4 train_ddp.py"`.

Interactive Jupyter: `"type": "jupyter"`, no command, same resource/mount fields.
For multi-node, half-card vGPU, datasets, port forwards and environment variables, see
[references/templates.md](references/templates.md) before writing the spec.

## Inspecting jobs

```bash
python3 "$CLI" jobs list --search <text> --status Running --type custom
python3 "$CLI" jobs list --days -1 --page-size 50
python3 "$CLI" jobs get <name-or-jobName> --events
python3 "$CLI" jobs get <jobName> --yaml --template
python3 "$CLI" jobs logs <jobName> --tail 500
```

The scripts resolve a display `name` to the cluster `jobName` automatically. If the
display name is ambiguous they stop and show the candidates — use the `jobName`
(`sg-…`, `jpt-…`, `vsc-…`).

`jobs get` returns `detail` (status, resources, timestamps, embedded events), `pods`
(namespace, node, IP, per-pod resources) and, on request, `events`, `yaml` and
`template`.

Status vocabulary: `Prequeue`/`Pending` → `Inqueue` → `Starting` → `Running` →
`Completed`/`Failed`; `Deleted` means stopped, `Freed` means auto-released,
`Preempted` means preempted. See [references/troubleshooting.md](references/troubleshooting.md)
for a stuck job.

## Stopping, deleting and resubmitting

```bash
python3 "$CLI" jobs stop <job> --dry-run        # show target and status
python3 "$CLI" jobs stop <job> --yes            # one DELETE: resources released, row = Deleted
python3 "$CLI" jobs delete <job> --yes          # DELETE until the record is purged
python3 "$CLI" jobs resubmit <job> --name retry-1 --dry-run
python3 "$CLI" jobs resubmit <job> --name retry-1 --yes
python3 "$CLI" jobs ssh <job>                    # enable SSH, returns ip/port
python3 "$CLI" jobs snapshot <job> --yes         # save the running container as an image
```

There is no restart endpoint. Re-submit by cloning the stored form template
(`jobs resubmit`), or by creating a new job from the same spec file. Cloning only works
for jobs created through the UI (API-created jobs may have an empty template).

Stop is one DELETE: the job stops and shows `Deleted`. Delete issues a second DELETE
to purge the metadata row. On a completed job the first DELETE already purges, so
`record not found` from a retry is success.

Always confirm the job name, owner and status with `jobs get` before stopping or
deleting, and never touch another user's job without explicit instruction.

## Inventories

```bash
python3 "$CLI" images list [--type custom]      # images available for new jobs
python3 "$CLI" images list --all                # paged registry records
python3 "$CLI" datasets                         # datasets visible to me
python3 "$CLI" files [/path]                    # user/public/account file spaces
python3 "$CLI" nodes                            # per-node capacity and free GPUs
python3 "$CLI" nodes <name>                     # GPU product, memory, driver, CUDA
python3 "$CLI" resources                        # GPU resource names, caps, free nodes
```

`nodes` reports `gpuTotal` (capacity), `gpuAllocatable`, `gpuUsed` and `gpuFree`
(`allocatable - used`, clamped at zero). `resources` adds the per-job cap
(`amountSingleMax`) and GPU product per node. Use these before promising a
user that a GPU request will fit.

Image creation is supported by the platform but was not tested here; see
[references/ui-fallback.md](references/ui-fallback.md) for the build pages and the
API endpoint list in [references/api.md](references/api.md).

## What goes through the API and what does not

| Capability | Path |
|---|---|
| Login / token verification | API |
| Create custom, Jupyter, Web IDE jobs | API |
| Create multi-node PyTorch/TensorFlow jobs | API (implemented, untested) |
| List / detail / events / YAML / template | API |
| Pod logs (snapshot) | API (base64-decoded by the script) |
| Stop / delete / purge | API (DELETE semantics above) |
| Clone / resubmit | API (template + create) |
| Quota, accounts, images, datasets, files, nodes, GPUs | API |
| Pick a specific GPU model card | UI (API targeting not confirmed) |
| Build an image, upload a dataset, share files | UI preferred / API partial |
| SSH endpoint (`jobs ssh`) | API |
| Save image / snapshot (`jobs snapshot`) | API (implemented, untested) |
| Live logs, terminal, Grafana metrics | UI |
| Restart in place | **does not exist**; clone instead |

## Output and errors

All scripts are non-interactive and print JSON. Parse the JSON instead of scraping
text. On failure the stderr JSON has `error.type`, `error.message` and often
`error.code` / `error.http_status`. Do not retry a destructive request blindly after a
timeout: read the job state again first.

Common fixes:

* exit 3 — token expired; refresh `CRATER_TOKEN`.
* exit 4 — wrong name or purged record; `record not found` here means the delete is
  already complete.
* exit 5 — API error; a job with no pods yet (queued or stopped) also lands here.
* exit 6 — you forgot `--yes`, or forgot to ask the user.
* HTTP 500 with code `50005` from storage — storage quota disabled or unavailable;
  retry without the storage-dependent action.

## Troubleshooting quick checks

| Symptom | Check first | Typical fix |
|---|---|---|
| Pending / Inqueue | `jobs get <job> --events`, `nodes`, `resources` | no free GPU, per-job cap exceeded, selector too narrow |
| ImagePullBackOff | events, `images list` | wrong tag/registry, wrong arch, private image not shared |
| CUDA OOM | `jobs logs` | smaller batch/sequence, full card instead of half card |
| Container OOMKilled | `jobs get` terminated state | raise `memory`, then resubmit |
| 401 / invalid token | `auth check` | refresh `CRATER_TOKEN`; password login re-authenticates |
| Storage error 50005 | `quota` | storage quota disabled; retry without the storage-dependent step |

Full playbook: [references/troubleshooting.md](references/troubleshooting.md).

## Known limitations

* No restart, no bulk delete, no job metrics endpoint (Grafana only).
* No queue selector on job creation; switch accounts instead.
* Quota caps may be missing (`null`) and resource-limit-check may be disabled; treat
  quota numbers as advisory and verify free GPUs.
* GPU model targeting by API is unverified; the UI model cards are authoritative.
* Multi-node PyTorch/TensorFlow, image builds, dataset creation and container
  snapshots were not exercised end-to-end (SSH was verified on a running job).
* API-created jobs have an empty form template and cannot be cloned from the platform;
  keep the spec file.
* Password login is implemented but was not exercised end-to-end; token auth was.

## References

* [references/api.md](references/api.md) — endpoints, payloads, list filters, delete
  semantics, deployment drift.
* [references/templates.md](references/templates.md) — job spec examples.
* [references/troubleshooting.md](references/troubleshooting.md) — Pending, image pull,
  OOM, quota, runtime limits, auth.
* [references/ui-fallback.md](references/ui-fallback.md) — browser steps when the API
  is not enough.
