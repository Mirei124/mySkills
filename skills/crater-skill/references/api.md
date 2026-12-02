# Crater REST API reference

All paths are relative to the platform base URL (`CRATER_URL`). Verified against a
live Crater deployment reporting `appVersion 1.4.2+dev.2.g360dff29` on 2026-12-02,
cross-checked with source commit `6d06c0ba`. Where the deployment differs from the
public source, the difference is called out under "Deployment drift".

## 1. Basics

| Item | Value |
|---|---|
| API root | `/api` |
| Versioned API | `/api/v1` |
| Admin API | `/api/v1/admin` |
| File storage API | `/api/ss` (separate storage server, same origin) |
| Response envelope | `{"code": 0, "data": ..., "msg": ""}`; non-zero `code` is an error |
| Auth header | `Authorization: Bearer <accessToken>` |
| Token type | HS256 JWT, normally valid ~1 hour |
| Cookie auth | None for the API (one TensorBoard exception) |
| Pagination keys | `page`, `page_size` (snake_case); `page_size` max 200 |

Common error codes:

| code / HTTP | Meaning |
|---|---|
| `40102`, HTTP 401 | Invalid or expired token |
| `40101` | Token expired / needs refresh |
| `99999` + HTTP 500, msg `record not found` | Job record already purged |
| `50005` | Storage quota could not be read (storage quota disabled) |
| `40302` | Feature not permitted (e.g. email alerts unverified) |

## 2. Authentication

| Method | Path | Body | Notes |
|---|---|---|---|
| GET | `/api/auth/mode` | — | public; `{enableLdap, enableNormalLogin, enableNormalRegister}` |
| POST | `/api/auth/login` | `{"auth":"normal"\|"ldap","username","password"}` | returns `{accessToken, refreshToken, context, user}` |
| GET | `/api/auth/check` | — | current `user`, `context` (`queue`, roles), `version` |
| POST | `/api/auth/refresh` | refresh token | used by the browser client; not required by these scripts |
| POST | `/api/v1/auth/switch` | `{"queue": "<account name>"}` | re-issues tokens for another account/queue |

`context.queue` is the internal account name (the UI calls it 账户 / account). It is
not a free-form queue selector: switch accounts to change where new jobs are billed
and scheduled.

Token auth was verified live. Password login uses the same documented endpoint but was
not exercised end-to-end (the test session obtained its token from the browser).

## 3. Job model

Two names identify a job:

* `name` — user-facing display name (may repeat, max 40 characters).
* `jobName` — server-generated cluster name (`sg-…` for custom, `jpt-…` for Jupyter,
  `vsc-…` for Web IDE, `tf-…` for TensorFlow). Detail, logs, stop and delete all use
  `jobName`.

Job families:

| Family | List/create stem | Create path |
|---|---|---|
| Volcano batch (default) | `vcjobs` | `POST /api/v1/vcjobs/{training\|jupyter\|webide\|pytorch\|tensorflow}` |
| Colocate scheduler | `aijobs` | different payloads; not covered |
| Sparse scheduler | `spjobs` | different payloads; not covered |

The account setting `scheduler` selects the family in the UI. The scripts assume
`vcjobs`, which is the normal lab configuration.

## 4. Read endpoints

| Method | Path | Params | Returns |
|---|---|---|---|
| GET | `/api/v1/vcjobs` | list query below | paged `{items,total,...}` |
| GET | `/api/v1/vcjobs/all` | same, all users (any authenticated user may call it) | paged |
| GET | `/api/v1/vcjobs/facets` | same filters | status/type counts |
| GET | `/api/v1/vcjobs/{jobName}/detail` | — | detail (owner or admin only) |
| GET | `/api/v1/vcjobs/{jobName}/pods` | — | pod list with namespace/node/IP |
| GET | `/api/v1/vcjobs/{jobName}/event` | — | Kubernetes events (singular `event`) |
| GET | `/api/v1/vcjobs/{jobName}/yaml` | — | Volcano Job YAML string |
| GET | `/api/v1/vcjobs/{jobName}/template` | — | stored create-form JSON string |
| GET | `/api/v1/vcjobs/{jobName}/billing` | — | billing record |
| GET | `/api/v1/vcjobs/{jobName}/token` | — | Jupyter `{baseURL,token,...}` |
| GET | `/api/v1/vcjobs/{jobName}/secret` | — | Web IDE connection info |

List query (deployed API):

| Param | Meaning |
|---|---|
| `search` | substring match on display name, jobName, owner, account |
| `status` | repeatable status filter, e.g. `Running`, `Deleted` |
| `phase` | raw phase filter in newer source; **ignored by the tested deployment** |
| `job_type` | repeatable `custom`, `jupyter`, `webide`, `pytorch`, `tensorflow` |
| `days` | `-1` all time; default 7 for `/all`, 30 for `/user/{name}` |
| `sort` | e.g. `-createdAt`; on the CLI use `--sort=-createdAt` |
| `node` | node name |

`detail` response shape:

```json
{
  "name": "display name", "jobName": "sg-...", "namespace": "crater-workspace",
  "username": "alice", "jobType": "custom", "queue": "Project A",
  "status": "Running", "podGroupPhase": "Running",
  "resources": {"cpu": "1", "memory": "2Gi", "nvidia.com/gpu": "1"},
  "createdAt": "...", "startedAt": "...", "completedAt": null,
  "events": [ ... Kubernetes events ... ], "terminatedStates": null,
  "scheduleData": {"imagePullTime": "0s", "imageSize": null},
  "profileData": null
}
```

## 5. Create

### 5.1 Common body

```json
{
  "name": "display-name",
  "resource": {"cpu": "8", "memory": "64Gi", "nvidia.com/gpu": "1"},
  "image": {"imageLink": "registry/ns/image:tag", "archs": ["linux/amd64"]},
  "volumeMounts": [
    {"type": 1, "subPath": "user", "mountPath": "/home/alice"},
    {"type": 2, "datasetID": 12, "subPath": "", "mountPath": "/data/imagenet"}
  ],
  "envs": [{"name": "HF_HOME", "value": "/home/alice/.cache/huggingface"}],
  "selectors": [{"key": "kubernetes.io/hostname", "operator": "In", "values": ["node-1"]}],
  "forwards": [{"type": 1, "name": "http", "port": 8888}],
  "alertEnabled": false,
  "sysAdminEnabled": false,
  "cpuPinningEnabled": false,
  "template": ""
}
```

* Mount `type: 1` = file space; `subPath` is `user`, `account` or `public`.
  Mount `type: 2` = dataset; `datasetID` is required and the mount is usually read-only.
* There is **no automatic home mount** when you call the API directly. Add
  `{"type":1,"subPath":"user","mountPath":"/home/<user>"}` yourself.
* `forwards.type`: `1` = Ingress, `2` = NodePort.
* `selectors` are raw Kubernetes node selectors. Node hostnames are visible in
  `GET /api/v1/nodes`.

### 5.2 Per-type bodies

`custom` (`POST /api/v1/vcjobs/training`):

```json
{
  "name": "train-run7",
  "resource": {"cpu": "16", "memory": "128Gi", "nvidia.com/gpu": "4"},
  "image": {"imageLink": "registry.example.org/pytorch:2.4", "archs": ["linux/amd64"]},
  "shell": "/crater-start.sh",
  "command": "torchrun --nproc_per_node=4 train.py",
  "workingDir": "/home/alice/proj",
  "volumeMounts": [{"type": 1, "subPath": "user", "mountPath": "/home/alice"}],
  "envs": [], "selectors": [], "forwards": [], "alertEnabled": false,
  "cpuPinningEnabled": false, "sysAdminEnabled": false, "template": ""
}
```

`workingDir` is required by the backend. The server runs `[shell, "-c", command]`,
so keep `shell` at `/crater-start.sh` unless you deliberately need another shell.

`jupyter` / `webide` (`POST /api/v1/vcjobs/jupyter|webide`): same common fields plus
`resource` and `image`; do not send `shell`, `command` or `workingDir` — the server
installs its own start command. `jupyter` exposes port 8888, `webide` its own server.

`pytorch` / `tensorflow` (`POST /api/v1/vcjobs/pytorch|tensorflow`): tasks array.

```json
{
  "name": "ddp-job",
  "tasks": [{
    "name": "worker", "replicas": 2,
    "resource": {"cpu": "8", "memory": "32Gi", "nvidia.com/gpu": "2"},
    "image": {"imageLink": "registry.example.org/pytorch:2.4", "archs": ["linux/amd64"]},
    "command": "torchrun --nnodes=2 --nproc_per_node=2 train.py",
    "workingDir": "/home/alice/proj",
    "ports": [{"name": "http", "port": 8080}]
  }],
  "volumeMounts": [], "envs": [], "selectors": [], "forwards": [],
  "alertEnabled": false, "template": ""
}
```

This multi-node path is implemented from source but **not verified end-to-end** in
this skill's tests.

### 5.3 GPU and vGPU resources

GPU resources are raw Kubernetes extended resources. The tested cluster exposes
`nvidia.com/gpu` with a per-job cap (`amountSingleMax`) of 8.

Observed full-card request: `{"nvidia.com/gpu": "1"}`.

Observed half-card request (UI "标准半卡", RTX 4090 12 GB / 50% compute):

```json
{
  "nvidia.com/gpu": "1",
  "nvidia.com/gpumem": "12k",
  "nvidia.com/gpucores": "50"
}
```

Use the real resource name returned by `GET /api/v1/resources` and
`GET /api/v1/resources/{id}/vgpu`. On this deployment the vGPU resource names were
`nvidia.com/gpumem` and `nvidia.com/gpucores`; the captured request used
`nvidia.com/gpumem=12k` and `nvidia.com/gpucores=50`.

Targeting a specific GPU model (RTX PRO 5000 vs RTX 4090) through the API was not
confirmed. The model cards in the UI may translate to node selectors; if exact model
placement matters, verify the resulting YAML and fall back to the UI. Node products
are visible under `GET /api/v1/nodes/{name}/gpu`.

### 5.4 Create response

The tested deployment returns the created Volcano Job object:

```json
{"code": 0, "data": {"metadata": {"name": "sg-alice-261202-abcd", ...}, "spec": {...}}}
```

The checked-out source returns the created job from the same handlers. If a variant
deployment returns `data: null`, the client falls back to
`GET /api/v1/vcjobs?search=<display name>`; treat `data.metadata.name` as optional.

## 6. Logs and events

| Need | Endpoint |
|---|---|
| Pod containers | `GET /api/v1/namespaces/{ns}/pods/{pod}/containers` |
| Log snapshot | `GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{ctr}/log?tailLines=200&timestamps=false&follow=false&previous=false` |
| Log stream | same path + `/stream` (chunked HTTP, base64 per line) |
| Pod events | `GET /api/v1/namespaces/{ns}/pods/{pod}/events` |
| Terminal | WS `/api/v1/websocket/namespaces/{ns}/pods/{pod}/containers/{ctr}/terminal` |
| Exec (CLI) | WS `/api/v1/vcjobs/{jobName}/exec?pod=&container=` |

The snapshot returns a **base64-encoded string** in `data`. A job running `sleep`
legitimately has an empty log, so empty output does not prove the request failed.
Query params are `tailLines`, `timestamps`, `follow`, `previous`.

Events are Kubernetes events (often English) and are also embedded in `detail.events`.
The UI shows only the last hour; the API returns what the cluster still holds.

## 7. Lifecycle

There is **no stop, restart, clone or resubmit endpoint**.

`DELETE /api/v1/vcjobs/{jobName}` behaves differently by current status:

| Current status | First DELETE | Second DELETE |
|---|---|---|
| Running / Pending / Inqueue | stops the job and sets status `Deleted`; metadata remains | purges the metadata row |
| Completed (tested); Failed / Terminated (per source) | deletes the metadata row immediately | returns `record not found` |

Therefore:

* **Stop** = one DELETE. Resources are released; the row shows 已停止 / `Deleted`.
* **Delete** = DELETE until `detail` returns not found (the scripts retry once).
* **Restart** does not exist. Re-submit = read `GET /{jobName}/template`, edit the
  `jobName`, POST the same create endpoint. The UI calls this 克隆 / Clone.
* `template` is empty for jobs created directly through the API with `"template": ""`.
  Such jobs cannot be cloned from their template; keep the original spec file instead.

## 8. Supporting endpoints

### Account, quota, usage

| Method | Path | Notes |
|---|---|---|
| GET | `/api/v1/context/quota` | `{cpu,memory,gpus}` with `allocated/guarantee/deserved/capability` |
| GET | `/api/v1/context/job-resource-summary?scope=personal` | running/pending job counts and used resources |
| GET | `/api/v1/context/job-permissions` | `{containerSysAdminEnabled}` |
| POST | `/api/v1/context/resource-limit-check` | `{"requestedResources":{"cpu":"1","memory":"2Gi"}}` |
| GET | `/api/v1/accounts` | accounts visible to me |
| GET | `/api/v1/accounts/by-name/{name}` | account detail; `quota` may be `{}` |

Deployment limitation: `context/quota` returned only `allocated` values (the current
allocation), with `guarantee`, `deserved` and `capability` all `null`; the account's
`quota` object was empty; `resource-limit-check` returned `enabled:false`. Do not
promise a hard numeric quota. Compute headroom from free GPUs
(free = `allocatable - used` for `nvidia.com/gpu` per node), per-resource `amountSingleMax`, and the
user's running jobs, then confirm with the user.

### Images

| Method | Path | Notes |
|---|---|---|
| GET | `/api/v1/images/available?type=<job type>` | image picker; returns `{images:[...]}` |
| GET | `/api/v1/images/image` | paged registry records (`page`, `page_size`) |
| GET | `/api/v1/images/kaniko` | build records |
| POST | `/api/v1/images/kaniko` | Python/APT build |
| POST | `/api/v1/images/dockerfile` | Dockerfile build |
| POST | `/api/v1/images/envd` | envd build |
| POST | `/api/v1/images/image` | import an existing image link |
| POST | `/api/v1/vcjobs/{jobName}/snapshot` | save a running container as an image |
| GET | `/api/v1/images/harbor` | registry host |

Image build permission is separate from job permission (`imageBuild` capability).
Builds were not exercised in testing; the registry host returned in `harbor` looked
like a placeholder on the test deployment. Prefer the UI (镜像制作) if a build fails.

### Datasets, files, nodes

| Method | Path | Notes |
|---|---|---|
| GET | `/api/v1/dataset/mydataset` | datasets visible to me |
| GET | `/api/v1/dataset/detail/{id}` | dataset detail |
| GET | `/api/ss/files` | roots: `user`, `public` (and `account` after joining one) |
| GET | `/api/ss/files/{path}` | directory listing |
| GET | `/api/v1/storage/capabilities` | `{quota_enabled,usage_readable,quota_readable}` |
| GET | `/api/v1/storage/my-quota` | storage quota; may be `50005` when disabled |
| GET | `/api/v1/nodes` | capacity / allocatable / used per node |
| GET | `/api/v1/nodes/{name}/gpu` | product, memory, driver, CUDA, per-GPU info |
| GET | `/api/v1/resources?withVendorDomain=true` | GPU resource names, totals, per-job caps |

`capacity["nvidia.com/gpu"]` is the total and `allocatable[...]` is the schedulable
amount, not the free amount. Free GPUs = `allocatable - used` (from the node's `used`
map), clamped at zero; the skill reports `gpuUsed` and `gpuFree` on that basis.
GPU utilisation maps (`gpuUtil`, `relateJobs`) were empty on the test deployment.

## 9. Deployment drift (source vs tested instance)

| Area | Public source | Tested deployment |
|---|---|---|
| List status filter | `phase` | `status`; `phase` is ignored |
| Template version | `20261030` (code) / `20260922` (docs) | stored jobs showed `20261103` |
| Storage quota | optional | disabled (`quota_enabled:false`, `my-quota` → 50005) |
| Job detail metrics | `profileData` / Grafana iframe | `profileData:null`; Grafana only |

vGPU resource names vary by deployment and GPU model. Read the real names from
`GET /api/v1/resources/{id}/vgpu` instead of hard-coding them.

## 10. Not available / not verified

* No per-job metrics REST endpoint. `/api/metrics` exposes only platform gauges; job
  monitoring is a Grafana iframe (`var-job=<jobName>`).
* No queue selector on job creation; switch accounts instead.
* No retry-count field for custom jobs.
* No bulk delete endpoint; loop over job names.
* Multi-node `pytorch`/`tensorflow`, image builds, dataset creation and container
  snapshots were not exercised end-to-end. SSH was verified on a running job.
