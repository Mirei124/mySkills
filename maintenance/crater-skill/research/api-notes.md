# Crater REST API reference (Go backend + browser client)

Repo: `<repo>/crater` (RAIDS-Lab Crater).
Every path below is cited as `path:line` **relative to the crater checkout root** (e.g.
`backend/internal/route.go:20`). Frontend citations are `frontend/src/...`.

Everything here was read from source. Nothing was executed (no servers, no builds).
Items I could not confirm from code are marked **[UNCERTAIN]**.

---

## 0. Five facts

| # | Fact |
|---|------|
| 1 | Base path is **`/api`**; almost every authenticated route is under **`/api/v1`**; admin routes under **`/api/v1/admin`**. There is no `/api/v2`. |
| 2 | Auth header is **`Authorization: Bearer <accessToken>`** (JWT, HS256). No cookies for the API (one exception: a TensorBoard access cookie, §5.4). |
| 3 | Job creation (interactive Jupyter): **`POST /api/v1/vcjobs/jupyter`**. Batch/custom: `POST /api/v1/vcjobs/training`. |
| 4 | There is **no "stop" endpoint**. Deleting is `DELETE /api/v1/vcjobs/{jobName}`; admin delete is `DELETE /api/v1/admin/vcjobs/{jobName}`. A "stop" in the UI is this DELETE. |
| 5 | There is **no restart/clone/re-submit endpoint either**. Re-submission = re-POST the create endpoint; `GET /api/v1/vcjobs/{name}/template` returns the stored form JSON used to refill the form. |

---

## 1. Topology, startup, route registration

### 1.1 Processes and ports

| Process | Entry point | Default port | Routes |
|---|---|---|---|
| `crater` backend (API + controller manager) | `backend/cmd/crater/main.go:48-106` | `:8088` (`charts/crater/values.yaml:328`, `backend/etc/example-config.yaml:7`) | `/api/**`, `/healthz`, `/swagger/*` |
| `storage-server` (WebDAV-ish file API) | `backend/cmd/storage-server/main.go:60-130` | `7320` (`CRATER_STORAGE_PORT` / `PORT`; default `"7320"`) | `/api/ss/**`, `/internal/storage/**` |
| frontend (static) | `frontend/` | — | `/` |

Startup chain: `main.go` → `helper.NewServerRunner(...)` → `StartServer()` builds
`http.Server{Addr: config.Port, Handler: internal.Register(registerConfig)}`
(`backend/cmd/crater/helper/server.go:61-67`), with `ReadHeaderTimeout = 10s`
(`server.go:49`).

Ingress wiring (`charts/crater/templates/ingress/`):

| Path | Service | File:line |
|---|---|---|
| `/api` (Prefix) | `crater-backend-svc:80` → container 8088 | `ingress-backend.yaml:28` |
| `/api/ss` (Prefix) | `webdav-service:7320` (storage-server) | `ingress-storage.yaml:24-32` |
| `/` (grafana proxy host) | `grafana-proxy:80` | `ingress-grafana-proxy.yaml:26-32` |

So one origin serves both: `/api/v1/...` hits the Go backend, `/api/ss/...` hits the storage server.

### 1.2 Route registration

`backend/internal/route.go:20-41` — `Register()` creates a bare `gin.New()` with
`gin.LoggerWithFormatter(middleware.FormatAccessLog)` + `gin.Recovery()`, adds
`GET /healthz`, then calls `RegisterService()` and mounts Swagger at `/swagger/*any`
with `docs.SwaggerInfo.BasePath = "/api"` (`route.go:36-38`).

**There is no CORS middleware** (no `cors` import/middleware anywhere in `backend/internal`).
The browser only works because it is same-origin behind the ingress. A headless client
must not rely on CORS.

`backend/internal/route.go:43-71` — three route classes:

| Class | Group prefix | Middleware | Source |
|---|---|---|---|
| Public | `/api` + `/<manager>` | none | `route.go:49-52` |
| Protected | `/api/v1` + `/<manager>` | `AuthProtected(UserBanService)` | `route.go:57-61` |
| Admin | `/api/v1/admin` + `/<manager>` | `AuthProtected(...)` + `AuthAdmin()` | `route.go:66-70` |

Prefixes are constants: `APIPrefix = "api"`, `APIV1Prefix = "api/v1"`,
`APIV1AdminPrefix = "api/v1/admin"` (`backend/pkg/constants/const.go:3-7`).

Each feature registers a `Manager` (`backend/internal/handler/interface.go:20`); the
manager's `GetName()` becomes the first path segment. Complete list:

| Manager name | URL stem | Code |
|---|---|---|
| `auth` | `/api/auth`, `/api/v1/auth` | `handler/auth.go:49` |
| `vcjobs` | `/api/v1/vcjobs`, `/api/v1/admin/vcjobs` | `handler/vcjob/vcjob.go:63` |
| `aijobs` | `/api/v1/aijobs` | `handler/aijob/emias.go:60` |
| `spjobs` | `/api/v1/spjobs` | `handler/spjob/spjob.go:60` |
| `jobtemplate` | `/api/v1/jobtemplate` | `handler/jobtemplate.go:27` |
| `images` | `/api/v1/images`, `/api/v1/admin/images` | `handler/image/interface.go:36` |
| `dataset` | `/api/v1/dataset` | `handler/dataset.go:48` |
| `storage` | `/api/v1/storage` | `handler/storage.go:96` **and** `handler/jwttoken.go:22` (two managers share the prefix) |
| `namespaces` | `/api/v1/namespaces` (pod logs/events/ports) | `handler/tool/podcontainer.go:110` |
| `websocket` | `/api/v1/websocket` (pod terminal) | `handler/tool/websocket.go:44` |
| `nodes` | `/api/v1/nodes` | `handler/node.go:74` |
| `resources` | `/api/v1/resources` | `handler/resource.go:46` |
| `context` | `/api/v1/context` | `handler/context.go:52` |
| `users` | `/api/v1/users` | `handler/user.go:46` |
| `accounts` | `/api/v1/accounts` | `handler/account.go:57` |
| `approvalorder` | `/api/v1/approvalorder` | `handler/approvalorder.go:45` |
| `statistics` | `/api/v1/statistics` | `handler/statistics.go:33` |
| `model-download` | `/api/v1/model-download` | `handler/modeldownload.go:79` |
| `system-config` | `/api/v1/system-config` | `handler/system_config.go:48` |
| `queue-quotas` | `/api/v1/admin/queue-quotas` | `handler/queue_quota.go:30` |
| `gpu-analysis` | `/api/v1/admin/gpu-analysis` | `handler/gpu_analysis.go:51` |
| `operations` | `/api/v1/admin/operations` | `handler/operations/operations.go:49` |
| `operation-logs` | `/api/v1/admin/operation-logs` | `handler/operations/operation_log.go:36` |
| `agent` | `/api/agent` (public), `/api/v1/agent` (protected) | `handler/agent.go:76` |
| `metrics` | `/api/metrics` | `handler/metrics.go:27` |
| `cli` | `/api/cli` | `handler/cli_compatibility.go:39` |
| `tensorboard` | `/api/tensorboard`, `/api/v1/tensorboard` | `handler/tensorboard/tensorboard.go:58` |
| `recommenddljob` | `/api/v1/recommenddljob` | `handler/recommenddljob.go:33` |

### 1.3 Response envelope (all JSON endpoints)

`backend/internal/resputil/response.go:12-19`:

```go
type Response[T any] struct {
    Code    bizerr.BizCode `json:"code"` // 0 == OK
    Data    T              `json:"data"`
    Message string         `json:"msg"`
}
```

```json
{ "code": 0, "data": { }, "msg": "" }
```

Paged payloads (`response.go:21-35`):

```json
{ "code": 0, "msg": "", "data": { "items": [], "total": 0, "page": 1, "page_size": 10 } }
```

Note the **snake_case `page_size`**; frontend mirrors it (`frontend/src/services/types.ts:45-50`).
Unpaged legacy lists use `{"total": n, "items": []}` (`response.go:21-24`).

Errors set HTTP status from the code group and `data: null`
(`backend/internal/resputil/handle.go:44-79`). Code catalog (`backend/internal/bizerr/groups.go`):

| Code | Meaning | Code | Meaning |
|---|---|---|---|
| 0 | OK | 40301 | PermissionDenied |
| 40001 | InvalidRequest (bad JSON) | 40302 | UserEmailNotVerified |
| 40003 | MissingParameter | 40303 | UserBanned |
| 40004 | ParameterError (validator) | 40304 | AccountDisabled |
| 40101 | TokenExpired | 40307 | NoProjectAccess |
| 40102 | TokenInvalid | 40401 | DataBaseNotFound |
| 40106 | InvalidCredentials | 40901 | ResourceAlreadyExists |
| 40109 | AccountNotActivated | 40902 | ResourceStatusError |
| | | 40905 | JobAdmissionFailed |

`40101` (expired) vs `40102` (invalid) is the signal the browser uses for silent refresh
(`frontend/src/services/session-client.ts:12-19`).

---

## 2. Authentication

### 2.1 Endpoints

| Method | Path | Auth | Body | Response `data` | Code |
|---|---|---|---|---|---|
| POST | `/api/auth/login` | none | `LoginReq` | `LoginResp` | `handler/auth.go:61`, `:375-425` |
| POST | `/api/auth/signup` | none | `SignupReq` | `LoginResp` | `handler/auth.go:63`, `:1043-1090` |
| POST | `/api/auth/refresh` | none | `{refreshToken}` | `{accessToken, refreshToken}` | `handler/auth.go:64`, `:1103-1130` |
| GET | `/api/auth/check` | optional Bearer | — | `CheckResp` or `null` | `handler/auth.go:62`, `:198-227` |
| GET | `/api/auth/mode` | none | — | `AuthModeResp` | `handler/auth.go:65`, `:174-184` |
| POST | `/api/v1/auth/switch` | Bearer | `{queue}` | `LoginResp` | `handler/auth.go:69`, `:1149-1167` |

There is **no OAuth/OIDC endpoint** in this backend. Only two methods:
`normal` (local bcrypt password) and `ldap` (`AuthMethodNormal` / `AuthMethodLDAP`,
`handler/auth.go:145-150`). A legacy `token` login field is explicitly rejected
(`handler/auth.go:383-387`, returns 403 "Legacy token login is no longer supported").

### 2.2 Request/response bodies

`LoginReq` (`handler/auth.go:74-80`) — `auth` is required, `username`/`password` are
pointers validated in code (both must be present):

```json
{ "auth": "normal", "username": "alice", "password": "s3cret" }
```

`LoginResp` (`handler/auth.go:82-87`):

```json
{
  "code": 0,
  "msg": "",
  "data": {
    "accessToken": "eyJhbGciOiJIUzI1NiIs...",
    "refreshToken": "eyJhbGciOiJIUzI1NiIs...",
    "context": {
      "queue": "alice",
      "roleQueue": 2,
      "rolePlatform": 2,
      "accessQueue": 3,
      "accessPublic": 3,
      "space": "alice-space"
    },
    "user": { "id": 7, "name": "alice", "nickname": "Alice", "email": "a@x.edu" }
  }
}
```

`context` is `AccountContext` (`handler/auth.go:95-102`). `Role`/`AccessMode` are **integers**:
Role `1=Guest, 2=User, 3=Admin`; AccessMode `1=NotAllowed, 2=ReadOnly, 3=ReadWrite`
(frontend enums: `frontend/src/services/api/auth.ts:62-74`).

`SignupReq` (`handler/auth.go:1037-1040`) — `{ "username": ..., "password": ... }`.
Username must match `^[a-z][a-z0-9-]{0,18}[a-z0-9]$`; password ≤ 72 bytes; requires
`auth.normal.allowRegister` (`handler/auth.go:1051-1067`).

`AuthModeResp` (`handler/auth.go:137-143`):

```json
{ "enableLdap": true, "ldapAlias": "LDAP", "ldapHelp": "…", "enableNormalLogin": false, "enableNormalRegister": false }
```

`CheckResp` (`handler/auth.go:89-93`) = `{ context, user, version }` where `version` is
`{appVersion, commitSHA, buildType, buildTime}` (`handler/auth.go:104-109`).
`GET /api/auth/check` with **no** `Authorization` header returns `code: 0, data: null`
(`handler/auth.go:199-203`) — useful as a liveness probe.

### 2.3 Token mechanics

`backend/internal/util/token.go`:

- Claims (`:20-31`): `purpose` (`access`|`refresh`), `ui` (userID), `qi` (accountID),
  `un` (username), `qn` (account name), `rq` (role in account), `rp` (platform role),
  `am`, `pa`, plus `exp`. **HS256 only**, `WithExpirationRequired()` (`:126`).
- Two secrets and two TTLs (`backend/pkg/config/token.go:3-20`):
  `ACCESS_TOKEN_EXPIRY_HOUR` default **1**, `REFRESH_TOKEN_EXPIRY_HOUR` default **168**
  (7 days), `ACCESS_TOKEN_SECRET`, `REFRESH_TOKEN_SECRET`, `CONTEXT_TIMEOUT` 2.
- `CreateTokens` (`:99-112`), `CheckToken` (`:114`), `CheckRefreshToken` (`:118`).
- Refresh rotates **both** tokens (`handler/auth.go:1124-1129`); the old refresh token
  remains valid until its own expiry (no server-side denylist — no session table).

Authorization is **stateless**: every protected request re-reads the user row and the
user↔account association (`backend/internal/middleware/jwt.go:33-68`), so disable/ban/profile
changes apply immediately, but the JWT's `rp`/`rq` are overwritten from the DB each request.

### 2.4 How the token is sent

`backend/internal/middleware/jwt_request.go:13-23`:

```go
header := c.Request.Header.Get("Authorization")
if strings.EqualFold(c.Request.Header.Get("Upgrade"), "websocket") && header == "" {
    return c.Query("token"), nil       // WS may pass ?token=
}
parts := strings.Fields(header)        // must be exactly 2 fields
if len(parts) != 2 || !strings.EqualFold(parts[0], "Bearer") { … error … }
return parts[1], nil
```

Rules:

| Case | Accepted |
|---|---|
| Normal HTTP | `Authorization: Bearer <accessToken>` (nothing else) |
| WebSocket (`Upgrade: websocket`) **with empty** Authorization | `?token=<accessToken>` |
| WebSocket **with** Authorization present | must be `Bearer …` (query ignored) |
| Cookie | never |

The admin exec WS explicitly requires the header (`handler/vcjob/exec.go:90-96`), so it is
CLI-only.

The browser client sets the header globally:
`request.headers.set('Authorization', `Bearer ${token}`)` in
`frontend/src/services/session-client.ts:145-150`, and on `401 + code 40101` calls
`POST auth/refresh` with `{refreshToken}` then replays the request once
(`session-client.ts:164-215`; refresh call at `:99-104`).

### 2.5 Obtaining a token programmatically

Only three preconditions: HTTP reachability, an enabled login method (`GET /api/auth/mode`),
and credentials.

```bash
BASE=https://crater.example.com

# 1. which methods are enabled
curl -s $BASE/api/auth/mode | jq '.data'

# 2. login (auth: "normal" | "ldap")
curl -s -X POST $BASE/api/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"auth":"ldap","username":"alice","password":"…"}' \
  | jq -r '.data.accessToken, .data.refreshToken'

# 3. verify
curl -s $BASE/api/auth/check -H "Authorization: Bearer $TOKEN" | jq '.data.user.name'

# 4. renew after ~1h (or on code 40101)
curl -s -X POST $BASE/api/auth/refresh -H 'Content-Type: application/json' \
  -d "{\"refreshToken\":\"$REFRESH\"}" | jq -r '.data.accessToken'

# 5. switch project (account) — needed when a job must live in another project queue
curl -s -X POST $BASE/api/v1/auth/switch -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"queue":"some-project"}'
```

The official CLI does exactly this: `cli/internal/api/paths.go:43` (`AuthLoginPath = "/api/auth/login"`),
`cli/internal/api/auth.go:58-90`, with `Authorization: Bearer` on later calls
(`cli/internal/api/session.go:132`).

The **initial login picks the project**: `loadLoginContext(user, projectID=0)` selects the
last `UserAccount` association whose `AccessMode != NA` (`handler/auth.go:294-334`). A user in
several projects must call `/api/v1/auth/switch` to change the `AccountID` baked into the JWT —
every job endpoint is scoped by it.

---

## 3. Job / task endpoints

### 3.1 Three job families — the frontend picks one by a local setting

`frontend/src/utils/store/index.ts:129-141`: `globalJobUrl` maps a `scheduler` setting to a
URL stem: `volcano → "vcjobs"` (default), `colocate → "aijobs"`, `sparse → "spjobs"`.
Same UI, different backend. A skill should default to `vcjobs`.

| Family | List | Create | Detail key | Notes |
|---|---|---|---|---|
| `vcjobs` (Volcano batch Job) | paged | jupyter / webide / training / pytorch / tensorflow | `jobName` (string) | full-featured, §3.2-3.6 |
| `aijobs` (colocate AI task) | unpaged array | training / jupyter | numeric `:id` | §3.8 |
| `spjobs` (SEACS/sparse recommend-DL) | unpaged array | training | `:name` | §3.9 |

### 3.2 `vcjobs` route table

Registration: `backend/internal/handler/vcjob/vcjob.go:81-124` (protected) and `:126-137` (admin).

#### Read

| Method | Path | Params | Response `data` | Code |
|---|---|---|---|---|
| GET | `/api/v1/vcjobs` | job-list query (§3.4) | `Page<JobResp>` | `vcjob.go:582-584` |
| GET | `/api/v1/vcjobs/facets` | same minus paging | `{facets:{job_type[],status[],phase[]}}` | `vcjob.go:649-651` |
| GET | `/api/v1/vcjobs/all` | same, `days` default 7 | `Page<JobResp>` | `vcjob.go:609-611` |
| GET | `/api/v1/vcjobs/all/facets` | same | `FacetResponse` (+ `owner`, `gpu_resource`) | `vcjob.go:670-672` |
| GET | `/api/v1/vcjobs/user/{username}` | same, `days` default 30 | `Page<JobResp>` | `vcjob.go:864-870` |
| GET | `/api/v1/vcjobs/user/{username}/facets` | same | `FacetResponse` | `vcjob.go:692-698` |
| GET | `/api/v1/vcjobs/{name}/detail` | — | `JobDetailResp` | `vcjob.go:972-1002` |
| GET | `/api/v1/vcjobs/{name}/pods` | — | `PodDetail[]` | `vcjob.go:1109-1181` |
| GET | `/api/v1/vcjobs/{name}/yaml` | — | YAML string | `vcjob.go:1183-1238` |
| GET | `/api/v1/vcjobs/{name}/template` | — | form-template JSON string | `vcjob.go:1240-1266` |
| GET | `/api/v1/vcjobs/{name}/event` | — | `[]v1.Event` (singular `event`!) | `vcjob.go:1268-1311` |
| GET | `/api/v1/vcjobs/{name}/token` | — | `JupyterTokenResp` (jupyter only) | `jupyter.go:198` |
| GET | `/api/v1/vcjobs/{name}/secret` | — | `JupyterTokenResp` (webide only) | `webide.go:179` |
| GET | `/api/v1/vcjobs/{name}/billing` | — | billing detail | `vcjob.go:1071` |
| GET | `/api/v1/vcjobs/billing` | `days`? | `JobBillingResp[]` | `vcjob.go:746` |
| GET | `/api/v1/vcjobs/billing/all` | | `JobBillingResp[]` | `vcjob.go:763` |
| GET | `/api/v1/vcjobs/billing/user/{username}` | | `JobBillingResp[]` | `vcjob.go:794` |

#### Write

| Method | Path | Body | Response `data` | Code |
|---|---|---|---|---|
| POST | `/api/v1/vcjobs/jupyter` | `CreateJupyterReq` | `null` | `jupyter.go:52` |
| POST | `/api/v1/vcjobs/webide` | `CreateJupyterReq` | `null` | `webide.go:35` |
| POST | `/api/v1/vcjobs/training` | `CreateCustomReq` | `null` | `custom.go:43` |
| POST | `/api/v1/vcjobs/pytorch` | `CreateTensorflowReq` | `null` | `pytorch.go:30` |
| POST | `/api/v1/vcjobs/tensorflow` | `CreateTensorflowReq` | `null` | `tensorflow.go:51` |
| POST | `/api/v1/vcjobs/{name}/snapshot` | none | new image link string | `jupyter.go:296-397` |
| POST | `/api/v1/vcjobs/{name}/ssh` | none | `{ip, port}` | `ssh.go:38-116` |
| PUT | `/api/v1/vcjobs/{name}/alert` | none | message string | `vcjob.go:1331-1352` |
| DELETE | `/api/v1/vcjobs/{name}` | none | `null` | `vcjob.go:271-273` → `:424-471` |
| GET (WS) | `/api/v1/vcjobs/{name}/exec` | — | WS, subprotocol `crater.exec.v1` | `exec.go:42-68` |

Admin (`/api/v1/admin/vcjobs`, `vcjob.go:126-137`): `GET ""`, `GET facets`,
`GET user/{username}`, `GET user/{username}/facets`, `GET billing`, `GET billing/user/{username}`,
`GET {name}/detail`, `GET {name}/billing`, `GET {name}/exec` (WS, header required),
`DELETE {name}`.

**Job-create responses carry no job id** — they return `data: null` and the caller must know
the generated name (`jpt-` jupyter `jupyter.go:95`, `vsc-` webide `webide.go:80`,
`sg-` custom `custom.go:85`, `pyt-` pytorch `pytorch.go:84`, `tf-` tensorflow
`tensorflow.go:106`; see `utils.GenerateJobName(prefix, username)`). So a headless flow should
either list jobs after creation (filter by `search`) or pre-check that `name` is unique —
see §3.4 "name vs jobName".

### 3.3 Create payloads

#### `CreateJupyterReq` (jupyter **and** webide) — `backend/internal/handler/vcjob/jupyter.go:30-35`

```go
type CreateJupyterReq struct {
    CreateJobCommon                 // inlined
    Resource v1.ResourceList        `json:"resource"`
    Image    ImageBaseInfo          `json:"image" binding:"required"`
}
```

#### `CreateCustomReq` (training / custom batch) — `backend/internal/handler/vcjob/custom.go:19-27`

```go
type CreateCustomReq struct {
    CreateJobCommon
    Resource   v1.ResourceList `json:"resource"`
    Image      ImageBaseInfo   `json:"image" binding:"required"`
    Shell      *string         `json:"shell"`
    Command    *string         `json:"command"`
    WorkingDir string          `json:"workingDir" binding:"required"`   // NOTE: required here
}
```

#### `CreateTensorflowReq` (tensorflow / pytorch) — `backend/internal/handler/vcjob/tensorflow.go:20-42`

```go
type TaskReq struct {
    Name       string          `json:"name"`
    Replicas   int32           `json:"replicas"`
    Resource   v1.ResourceList `json:"resource"`
    Image      ImageBaseInfo   `json:"image"`
    Shell      *string         `json:"shell"`
    Command    *string         `json:"command"`
    WorkingDir *string         `json:"workingDir"`
    Ports      []PortReq       `json:"ports"`     // {name, port}
}
type CreateTensorflowReq struct {
    CreateJobCommon
    Tasks []TaskReq `json:"tasks"`
}
```

#### `CreateJobCommon` — `backend/internal/handler/vcjob/vcjob.go:229-241`

| Field | Type | Required | Notes |
|---|---|---|---|
| `name` | string | **yes** (`binding:"required"`) | display name (Chinese OK) |
| `volumeMounts` | `[]VolumeMount` | no | see below |
| `datasetMounts` | `[]{datasetID,mountPath}` | no | legacy convenience; prefer `volumeMounts` type 2 |
| `envs` | `[]v1.EnvVar` | no | `{name,value}` or `valueFrom` |
| `selectors` | `[]v1.NodeSelectorRequirement` | no | `{key, operator, values[]}` |
| `template` | string | no (empty ok) | serialized form for later re-submit |
| `alertEnabled` | bool | no | requires verified email or 403 40302 |
| `sysAdminEnabled` | bool | no | admin-only capability; checked at runtime |
| `cpuPinningEnabled` | bool | no | |
| `forwards` | `[]Forward` | no | `{type:int, name:string, port:int32}` (`internal/service/vcjob/runtime.go:30-34`; type `1=Ingress, 2=NodePort`) |

Helpers:

- `ImageBaseInfo` = `{"imageLink": "harbor.example.com/proj/img:tag", "archs": ["linux/amd64"]}`
  (`handler/vcjob/util.go:99-102`).
- `VolumeMount` (`backend/internal/util/volumes.go:16-37`):
  `{"type": 1|2, "datasetID": uint, "subPath": "...", "mountPath": "..."}`.
  `1 = FileType` — `subPath` must start with `user`, `account`, or `public`
  (`volumes.go:76-125`); `2 = DataType` — dataset, mounted read-only unless the dataset is
  editable. The TS interface in `frontend/src/services/api/vcjob.ts:478-481` omits
  `type`/`datasetID`, but the runtime schema sends them (`frontend/src/utils/form.ts:138-145`).

Example — Jupyter:

```json
{
  "name": "alice-llm-playground",
  "resource": {
    "cpu": "8",
    "memory": "64Gi",
    "nvidia.com/A100": "1"
  },
  "image": { "imageLink": "harbor.example.com/alice/jupyter:2026-01", "archs": ["linux/amd64"] },
  "volumeMounts": [
    { "type": 1, "subPath": "user", "mountPath": "/home/alice" },
    { "type": 2, "datasetID": 12, "subPath": "", "mountPath": "/data/imagenet" }
  ],
  "envs": [{ "name": "HF_HOME", "value": "/home/alice/.cache/huggingface" }],
  "selectors": [{ "key": "crater.raids.io/gpu-type", "operator": "In", "values": ["A100"] }],
  "alertEnabled": true,
  "sysAdminEnabled": false,
  "cpuPinningEnabled": false,
  "forwards": [{ "type": 1, "name": "http", "port": 8888 }],
  "template": "{\"jobName\":\"alice-llm-playground\", ... }"
}
```

Example — custom/batch (`training`), the closest thing to a "batch job":

```json
{
  "name": "alice-train-run7",
  "resource": { "cpu": "16", "memory": "128Gi", "nvidia.com/A100": "4" },
  "image": { "imageLink": "harbor.example.com/alice/torch:2.4", "archs": ["linux/amd64"] },
  "workingDir": "/home/alice/proj",
  "command": "python train.py --epochs 10",
  "shell": "/bin/bash",
  "volumeMounts": [{ "type": 1, "subPath": "user", "mountPath": "/home/alice" }],
  "envs": [], "selectors": [], "alertEnabled": false, "template": ""
}
```

Field semantics worth knowing:

- `command` is wrapped: interactive jobs get a fixed jupyter/webide start command
  (`jupyter.go:97-110`), so `shell`/`command` are only meaningful for `training` and for
  per-task `command` in pytorch/tensorflow.
- `resource` keys are raw Kubernetes extended-resource names, e.g. `nvidia.com/A100`
  (frontend `convertToResourceList`, `frontend/src/utils/form.ts:366-383`; it always sets
  `cpu` and `memory` as `"<n>Gi"` strings).
- Server-side pre-checks before creation, in order (`vcjob.go:193-244`): user-ban capability
  → billing balance → interactive limit (`aitaskctl.CheckInteractiveLimitBeforeCreate`, only
  when `requireInteractiveLimit`; jupyter/webide = true, training/pytorch/tensorflow = false)
  → per-account resource check → storage quota on mounts
  (`util.CheckStorageQuota`) → `EnsureAccountQueueExists` / `EnsureUserQueueExists`
  → email verification when `alertEnabled`.
- Pytorch/tensorflow set `MaxRetry`, `RestartPolicyOnFailure` and a `RestartJobAction` in the
  Volcano event list (`pytorch.go:166,191`; `custom.go:123`; `jupyter.go:158`; `webide.go:139`).
  This is where the word "restart" in the codebase comes from — it is a *pod* policy, not an API.

### 3.4 List query params (vcjobs)

`jobListQuery` — `backend/internal/handler/vcjob/list.go:45-56`, binding `:58-107`:

| Param | Type | Default | Validation / meaning |
|---|---|---|---|
| `page` | int | 1 | `min=1` |
| `page_size` | int | 10 | `min=1,max=200` |
| `sort` | string | `-createdAt,-id` | ≤3 comma-separated fields, `-` = desc. Allowed: `id,name,jobName,owner,queue,jobType,status,phase,billedPointsTotal,createdAt,startedAt,completedAt` (`list.go:110-145`) |
| `search` | string | — | ≤128 runes; ILIKE over name, jobName, queue, owner name/nickname, account name/nickname (`list.go:246-260`) |
| `days` | int | self:`-1`, all:7, user:30 | `-1` = all time, else `>0` (`list.go:94-99`) |
| `job_type` | []string | — | repeatable; one of `jupyter,webide,pytorch,tensorflow,kuberay,deepspeed,openmpi,custom` (`list.go:147-156`) |
| `status` | []string | — | repeatable; raw status |
| `phase` | []string | — | ≤20; comma or repeat. `Init,Pending,Inqueue,Starting,Running,Restarting,Completing,Completed,Aborting,Aborted,Terminating,Terminated,Failed,Deleted,Freed` (`list.go:158-166`) |
| `node` | string | — | matches membership in the job's `nodes` JSON array (`list.go:243-245`) |

Gotchas:

- `job_type`/`status`/`phase` are **repeated** params (`?phase=Running&phase=Pending`), and
  `phase` additionally splits on commas.
- The frontend maps display status → `phase` and collapses `Prequeue`→`Pending`
  (`frontend/src/services/api/vcjob.ts:181-184, 295-315`), and `sort=status` → `sort=phase`.
- `JobResp` has **both** `name` (display) and `jobName` (cluster name). Delete/detail/log calls
  need `jobName` (`vcjob.go:531-550`).
- `GET /api/v1/vcjobs/all` is available to **any** authenticated user (no admin gate,
  `vcjob.go:86`), while `{name}/detail` is owner-or-admin only
  (`internal/service/vcjob/access.go:12-19`: `AccountID = token.AccountID AND UserID = token.UserID`
  unless `RolePlatform == Admin`).

`JobResp` (`vcjob.go:531-550`):

```json
{
  "name": "alice-train-run7", "jobName": "sg-alice-260312-1a2b",
  "owner": "Alice", "userInfo": { "username": "alice", "nickname": "Alice" },
  "jobType": "custom", "queue": "Alice Project",
  "status": "Running", "podGroupPhase": "Running",
  "createdAt": "2026-03-12T02:11:04Z", "startedAt": "2026-03-12T02:12:31Z",
  "completedAt": null,
  "nodes": ["gpu-node-3"], "resources": { "cpu": "16", "memory": "128Gi", "nvidia.com/A100": "4" },
  "locked": false, "permanentLocked": false, "lockedTimestamp": null,
  "billedPointsTotal": 12.5
}
```

`JobDetailResp` (`vcjob.go:899-921`) adds: `namespace`, `username`, `nickname`, `jobType`
(enum), `profileData` (see §5.5), `scheduleData` (`{imagePullTime, imageSize}`),
`events` (`[]v1.Event`), `terminatedStates` (`[]v1.ContainerStateTerminated`).

`PodDetail` (`vcjob.go:940-948`):
`{name, namespace, nodename, ip, port, resource, phase}`; `port` is a concatenated
`"name:port,name:port"` string (`vcjob.go:1148-1157`).

### 3.5 Logs, events, exec, terminal — which are streaming

| Need | Endpoint | Transport | Code |
|---|---|---|---|
| Pod log snapshot | `GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{ctr}/log` | JSON, `data` = base64 string of the raw log | `handler/tool/log.go:113-151` |
| Pod log stream | `GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{ctr}/log/stream` | chunked HTTP, **base64 per line**, not SSE | `handler/tool/log.go:20-94` |
| Pod events | `GET /api/v1/namespaces/{ns}/pods/{pod}/events` | JSON | `handler/tool/podcontainer.go:833` |
| Pod containers | `GET /api/v1/namespaces/{ns}/pods/{pod}/containers` | JSON | `handler/tool/podcontainer.go:731` |
| Interactive shell (browser) | `GET /api/v1/websocket/namespaces/{ns}/pods/{pod}/containers/{ctr}/terminal` | WebSocket, JSON frames `{op,data,cols,rows}` | `handler/tool/websocket.go:49-52, 52-57` |
| Exec in a **job** (CLI) | `GET /api/v1/vcjobs/{name}/exec?pod=&container=` | WebSocket, subprotocol `crater.exec.v1` | `handler/vcjob/exec.go:42-68` |
| Admin exec | `GET /api/v1/admin/vcjobs/{name}/exec` | same, Bearer header mandatory | `handler/vcjob/exec.go:90` |

Log query params (`PodContainerLogQueryReq`, `handler/tool/podcontainer.go:809-815`):
`tailLines` (int), `timestamps` (bool), `follow` (bool, snapshot endpoint only),
`previous` (bool). The stream endpoint forces `follow=true` and ignores `follow`
(`log.go:55-60`).

`{pod}` may be either a pod name or a **Volcano job name**: the handler re-resolves via
label `job-name=<pod>` (`log.go:41-46`). Permission for the stream path is a weak substring
test `strings.Contains(req.PodName, token.Username)` unless admin (`log.go:34-37`); the
snapshot path performs **no** ownership check at all — notable access-control asymmetry.

Frontend behaviour matches: `frontend/src/components/codeblock/log-dialog.tsx:200-210`
requests `v1/namespaces/.../log/stream?timestamps=…` with `Accept: application/octet-stream`,
`timeout: false`, then decodes lines from base64 (`:258-268`). It does **not** use SSE
anywhere; the only `EventSource`-free streaming pattern in the repo is this chunked reader
plus WebSockets.

### 3.6 Delete / "stop" semantics

`DELETE /api/v1/vcjobs/{name}` → `deleteJob(c, false)` (`vcjob.go:424-471`):

1. Load the job (owner-or-admin).
2. Fetch the live Volcano `Job` from `config.Namespaces.Job`.
3. If the cluster phase is `Failed|Completed|Aborted|Terminated` → delete the DB record and
   settle billing; otherwise keep the record and `UPDATE status = Deleted, completedTimestamp = now`.
4. If the cluster object exists → delete it (this is the actual "stop").
5. Return `{code:0, data:null}`.

Admin delete (`DELETE /api/v1/admin/vcjobs/{name}`) is the same path with
`recordAdminOperation=true`, writing an `OpTypeDeleteJob` operation log (`vcjob.go:506-508`).

Related admin-only "keep/lock" controls that look like job actions but live elsewhere:

| Method | Path | Body | Code |
|---|---|---|---|
| PUT | `/api/v1/admin/operations/keep/{name}` | — | `handler/operations/operations.go:57` |
| PUT | `/api/v1/admin/operations/add/locktime` | `{name, isPermanent, days, hours, minutes}` | `operations.go:61` |
| PUT | `/api/v1/admin/operations/clear/locktime` | `{name}` | `operations.go:62` |
| POST | `/api/v1/admin/operations/clean/clean-waiting-jupyter-job` | `{waitMinitues, jobTypes[]}` | `operations.go:65`; `pkg/cleaner/clean_waiting.go:22` |
| POST | `/api/v1/admin/operations/clean/clean-waiting-custom-job` | same | `operations.go:66` |
| POST | `/api/v1/admin/operations/clean/clean-low-gpu-usage-job` | `{timeRange, waitTime?, util?}` | `operations.go:64` |
| POST | `/api/v1/admin/operations/clean/clean-long-running-job` | `{batchDays?, interactiveDays?}` | `operations.go:63` |
| GET/PUT | `/api/v1/admin/operations/cronjob` | config object | `operations.go:58-59` |

Note the field is literally spelled **`waitMinitues`** (typo, in the Go struct at
`pkg/cleaner/clean_waiting.go:22` and faithfully sent by the frontend at
`frontend/src/services/api/vcjob.ts:705-717`). Do not "fix" it client-side.

### 3.7 What does **not** exist

| Imagined endpoint | Reality |
|---|---|
| `POST /vcjobs/{name}/stop` / `/cancel` | absent. Use `DELETE /api/v1/vcjobs/{name}` |
| `POST /vcjobs/{name}/restart` | absent. "Restart" only appears as Volcano `RestartJobAction` in created specs |
| `POST /vcjobs/{name}/clone` or `/resubmit` | absent. Clone = `GET {name}/template` → user edits → `POST` create again (`frontend/src/routes/portal/jobs/new/*.tsx`, e.g. `single-job.tsx:256-280`, restore at `emias-jupyter-job.tsx:182`) |
| `GET /vcjobs/{name}/metrics` | absent. Metrics are `profileData` inside `{name}/detail`, plus Grafana iframe URLs from `/config.json` (§5.5) |
| `GET /vcjobs/{name}/logs` | absent. Logs are per-pod under `/api/v1/namespaces/...` |
| A "job list by template" or "queue" endpoint under vcjobs | absent |

### 3.8 `aijobs` (colocate scheduler)

Registration `backend/internal/handler/aijob/emias.go:73-92`.

| Method | Path | Params / body | Response | Code |
|---|---|---|---|---|
| GET | `/api/v1/aijobs` | — | `AIJobResp[]` (**unpaged**) | `emias.go:319` |
| GET | `/api/v1/aijobs/all` | — | `AIJobResp[]` | `emias.go` |
| GET | `/api/v1/aijobs/quota` | — | quota | `emias.go` |
| GET | `/api/v1/aijobs/{id}/detail` | numeric id | detail | `emias.go` |
| GET | `/api/v1/aijobs/{id}/yaml` | | YAML string | `emias.go` |
| GET | `/api/v1/aijobs/{id}/pods` | | `PodDetail[]` | `emias.go:263` |
| GET | `/api/v1/aijobs/{id}/event` | | events | `emias.go` |
| GET | `/api/v1/aijobs/{id}/token` | | Jupyter token | `emias.go` |
| POST | `/api/v1/aijobs/training` | `CreateAIJobReq` = `CreateCustomReq` + `{slo:uint}` | — | `emias.go:293-298` |
| POST | `/api/v1/aijobs/jupyter` | `CreateJupyterReq` (= shared common + `resource` + `image`) | — | `emias.go:238-243` |
| DELETE | `/api/v1/aijobs/{id}` | — | — | `emias.go` |

`:id` is the DB task id, resolved as `(AccountName, id)` (`emias.go:270`). `AIJobResp` embeds
`vcjob.JobResp` and adds `{id, priority, profileStatus}` (`emias.go:300-305`).

### 3.9 `spjobs` (sparse / SEACS)

Registration `backend/internal/handler/spjob/spjob.go:74-88`.

| Method | Path | Body / params | Response | Code |
|---|---|---|---|---|
| GET | `/api/v1/spjobs` and `/api/v1/spjobs/all` | — | `vcjob.JobResp[]`, unpaged | `spjob.go:230` |
| GET | `/api/v1/spjobs/{name}/detail` | | detail | `spjob.go` |
| GET | `/api/v1/spjobs/{name}/yaml` | | YAML | `spjob.go` |
| GET | `/api/v1/spjobs/{name}/pods` | | pods | `spjob.go` |
| GET | `/api/v1/spjobs/{name}/events` | **plural** here | events | `spjob.go` |
| POST | `/api/v1/spjobs/training` | `CreateRecommendDLJobReq` | — | `spjob.go:120` |
| POST | `/api/v1/spjobs/analyze` | analyze request | — | `spjob.go:87` |
| DELETE | `/api/v1/spjobs/{name}` | — | — | `spjob.go:77` |

`CreateRecommendDLJobReq` (`spjob.go:100-112`) embeds `vcjob.CreateCustomReq` and adds
`runningType, macs, params, batchSize, embeddingSizeTotal, embeddingDimTotal,
embeddingTableCount, vocabularySize[], embeddingDim[], replicas, inputTensor[]`.
Non-admin users see only their own jobs (`rolePermit`, `spjob.go:89-98`).
Duplicated analyze route also exists at `POST /api/v1/recommenddljob/analyze`
(`handler/recommenddljob.go:35-37`).

### 3.10 Job templates (`/api/v1/jobtemplate`)

Registration `backend/internal/handler/jobtemplate.go:37-43`.

| Method | Path | Params / body | Response `data` | Code |
|---|---|---|---|---|
| GET | `/api/v1/jobtemplate/list` | `page`, `page_size` (≤200), `search`, `owner=all\|mine\|others`, `sort=createdAt\|-createdAt` | `Page<JobTemplateresp>` | `jobtemplate.go:50-58` |
| GET | `/api/v1/jobtemplate/{id}` | path id | `JobTemplateresp` | `:41` |
| POST | `/api/v1/jobtemplate/create` | `JobTemplateReq` | `{id}` | `:40`, `:212-252` |
| PUT | `/api/v1/jobtemplate/update/{id}` | `UpdateJobTemplateReq` (**also requires `id` in the body**; the path id is ignored) | message | `:42`, `:292-330` |
| DELETE | `/api/v1/jobtemplate/delete/{id}` | — | message | `:39` |

`JobTemplateReq` = `{name*, describe, document, template*}` (`jobtemplate.go:212-217`) where
`template` is the same serialized-form JSON string as in job creation.
`JobTemplateresp` = `{id,name,describe,document,template,createdAt,userInfo}`
(`jobtemplate.go:60-69`). This is the closest thing to a reusable/scheduled job definition.

---

## 4. Supporting endpoints

All paths below are under the protected router (`AuthProtected`) unless marked **admin**
or **public**.

### 4.1 Current user & session context

| Method | Path | Response | Code |
|---|---|---|---|
| GET | `/api/v1/users/{name}` | user | `handler/user.go:53` |
| GET | `/api/v1/users/ban` | own ban status | `user.go:51` |
| GET | `/api/v1/users/{name}/ban` | visible ban status | `user.go:52` |
| GET | `/api/v1/users/email/verified` | bool | `user.go:54` |
| GET | `/api/v1/context/quota` | `QuotaResp` | `context.go:57`, `:133-174` |
| GET | `/api/v1/context/job-permissions` | `{containerSysAdminEnabled: bool}` | `context.go:58`; `service/user_job_security.go:32-34` |
| GET | `/api/v1/context/job-resource-summary` | `JobResourceSummaryResp` (`?scope=personal`) | `context.go:59`, `:188` |
| POST | `/api/v1/context/resource-limit-check` | `{requestedResources: map[string]string}` | `context.go:60`; req at `:77-79` |
| GET | `/api/v1/context/billing/summary` | `BillingSummaryResp` | `context.go:61` |
| PUT | `/api/v1/context/attributes` | update profile | `context.go:62` |
| POST | `/api/v1/context/email/code` | `{email}` | `context.go:63` |
| POST | `/api/v1/context/email/update` | `{email, code}` | `context.go:64` |

`QuotaResp` (`backend/internal/payload/response.go:6-24`):

```json
{
  "cpu":    { "label": "cpu", "allocated": {"amount": 8000, "format": "m"},
              "guarantee": {...}, "deserved": {...}, "capability": {...} },
  "memory": { "label": "mem", ... },
  "gpus":   [ { "label": "A100", "allocated": {...}, "capability": {...} } ]
}
```

`job-permissions.containerSysAdminEnabled` is the **only** authoritative answer for whether
`sysAdminEnabled: true` will be accepted on job create (`context.go:57-63`); do not trust a
token or a saved template.

### 4.2 Projects ("accounts" — this is what `queue` means in the API)

Namespaces/queues in the UI are `Account` rows; the JWT field is still called `queue`.

| Method | Path | Notes | Code |
|---|---|---|---|
| GET | `/api/v1/accounts` | accounts accessible to me (`{id,name,role,accessmode}[]`) | `handler/account.go:115` |
| GET | `/api/v1/accounts/by-name/{name}` | | `account.go:116` |
| GET/PUT | `/api/v1/accounts/{aid}/billing/config` | | `account.go:122-123` |
| GET | `/api/v1/accounts/{aid}/billing/members` | | `account.go:124` |
| PUT | `/api/v1/accounts/{aid}/billing/members/{uid}` | | `account.go:125` |
| POST | `/api/v1/accounts/{aid}/billing/reset` | | `account.go:126` |
| GET | `/api/v1/accounts/{aid}/users` | members | `account.go:134` |
| GET | `/api/v1/accounts/{aid}/users/out` | non-members | `account.go:133` |
| POST | `/api/v1/accounts/{aid}/users/{uid}` | add member | `account.go:130` |
| POST | `/api/v1/accounts/{aid}/users/{uid}/update` | | `account.go:131` |
| PUT | `/api/v1/accounts/{aid}/users/{uid}` | partial/batch | `account.go:135` |
| DELETE | `/api/v1/accounts/{aid}/users/{uid}` | | `account.go:132` |
| **admin** GET/POST | `/api/v1/admin/accounts` | list (paged) / create | `account.go:139-140` |
| **admin** GET/PUT/DELETE | `/api/v1/admin/accounts/{aid}` | get / update / delete | `account.go:141,148,149` |
| **admin** GET | `/api/v1/admin/accounts/{aid}/quota` | `QuotaResp` | `account.go:142` |
| **admin** GET/POST | `/api/v1/admin/accounts/userIn/{aid}`, `userOutOf/{aid}` | members | `account.go:152-153` |
| **admin** POST/DELETE | `/api/v1/admin/accounts/add/{aid}/{uid}`, `/{aid}/{uid}` | add / remove member | `account.go:150,154` |
| **admin** GET/POST/PUT/DELETE | `/api/v1/admin/queue-quotas[/{id}]` | quota CRUD, table only (no read for users) | `handler/queue_quota.go:35-38` |

`ICreateOrUpdateAccount` (from the browser, `frontend/src/services/api/account.ts:45-51`):

```json
{ "name": "ml-lab", "quota": { "guaranteed": {"cpu": "100"}, "deserved": {...}, "capability": {...} },
  "expiredAt": "2027-01-01T00:00:00Z", "withoutVolcano": false, "admins": [3, 9] }
```

`ProjectBasic` returned by `GET /accounts` uses the key **`accessmode`** (lowercase, no camel
case) — `frontend/src/services/api/account.ts:34-39`.

### 4.3 Resources / flavors / accelerators

| Method | Path | Params | Response | Code |
|---|---|---|---|---|
| GET | `/api/v1/resources` | `withVendorDomain` bool, `domainPrefix` (RFC1123) | `ResourceResp[]` | `handler/resource.go:51`, req `:72-99` |
| GET | `/api/v1/resources/billing/prices` | — | `[{id,name,label,unitPrice}]` | `resource.go:52`, `:93-98` |
| GET | `/api/v1/resources/{id}/networks` | — | RDMA links | `resource.go:53` |
| GET | `/api/v1/resources/{id}/vgpu` | — | vGPU links | `resource.go:54` |
| **admin** POST | `/api/v1/admin/resources/sync` | — | — | `resource.go:58` |
| **admin** PUT/DELETE | `/api/v1/admin/resources/{id}` | update / delete | — | `resource.go:59,61` |
| **admin** PUT | `/api/v1/admin/resources/{id}/billing/unit-price` | price | — | `resource.go:60` |
| **admin** POST/GET/DELETE | `/api/v1/admin/resources/{id}/networks[/{networkId}]` | — | — | `resource.go:62-64` |
| **admin** POST/GET/PUT/DELETE | `/api/v1/admin/resources/{id}/vgpu[/{vgpuId}]` | — | — | `resource.go:66-69` |

`ResourceResp` (`resource.go:79-91`): `{ID, name, vendorDomain, resourceType, amount,
amountSingleMax, format, priority, label, type, networks}` — this is the "flavor" table
(amount/amountSingleMax = total and per-job cap).

### 4.4 Nodes / GPUs

| Method | Path | Response | Code |
|---|---|---|---|
| GET | `/api/v1/nodes` | node summaries | `handler/node.go:79` |
| GET | `/api/v1/nodes/{name}` | node detail | `node.go:81` |
| GET | `/api/v1/nodes/{name}/pods` | pods on node | `node.go:82` |
| GET | `/api/v1/nodes/{name}/gpu` | GPU info/util per GPU | `node.go:83` |
| PUT | `/api/v1/nodes/{name}` | toggle unschedulable | `node.go:80` |
| **admin** GET | `/api/v1/admin/nodes`, `/{name}/pods`, `/{name}/gpu`, `/{name}/mark` | | `node.go:87-90` |
| **admin** POST/DELETE | `/api/v1/admin/nodes/{name}/label` | label body | `node.go:91-92` |
| **admin** POST/DELETE | `/api/v1/admin/nodes/{name}/annotation` | | `node.go:93-94` |
| **admin** POST/DELETE | `/api/v1/admin/nodes/{name}/taint` | | `node.go:95-96` |
| **admin** POST | `/api/v1/admin/nodes/{name}/drain` | | `node.go:97` |

`ListNode` returns whatever `nodeClient.ListNodes` produces (a wrapper struct, not `v1.Node`)
— exact JSON was **not** traced; treat fields as **[UNCERTAIN]** and prefer `{name}/gpu`.

### 4.5 Images (build + registry)

Registration `backend/internal/handler/image/interface.go:36-68` (protected), `:71-83` (admin).

| Method | Path | Body / params | Code |
|---|---|---|---|
| GET | `/api/v1/images/image` | page query: `page,page_size,search,imageShareStatus[],sort` | `interface.go:43`; `image/image.go:1196` |
| POST | `/api/v1/images/image` | `UploadImageRequest` | `interface.go:44`; `types.go:47-53` |
| DELETE | `/api/v1/images/image/{id}` | — | `interface.go:45`; `image.go:101` |
| GET | `/api/v1/images/available` | `?type=<jobType>` — **the param is accepted but ignored** | `interface.go:47`; `image.go:75-89` |
| GET | `/api/v1/images/kaniko` | build records, page query as above + `status[]` | `interface.go:37`; `buildmgr.go:515` |
| POST | `/api/v1/images/kaniko` | `CreateKanikoRequest` (pip/apt build) | `interface.go:38`; `build.go:30` |
| POST | `/api/v1/images/dockerfile` | `CreateByDockerfileRequest` | `interface.go:39`; `build.go:72` |
| POST | `/api/v1/images/envd` | `CreateByEnvdRequest` | `interface.go:40`; `build.go:151` |
| POST | `/api/v1/images/remove` | `{id}` cancel/remove build | `interface.go:41` |
| GET | `/api/v1/images/getbyname` | `?name=&id=` | `interface.go:48`; `types.go:76-79` |
| GET | `/api/v1/images/podname` | `?id=` (build pod) | `interface.go:51`; `types.go:81-83` |
| GET | `/api/v1/images/template` | `?name=` | `interface.go:60` |
| GET | `/api/v1/images/harbor` | registry host | `interface.go:58` |
| GET | `/api/v1/images/cudabaseimage` | allowed CUDA bases | `interface.go:67` |
| GET | `/api/v1/images/quota` | project quota | `interface.go:53` |
| POST | `/api/v1/images/quota` | `{size:int64}` | `interface.go:49`; `types.go:89-91` |
| POST | `/api/v1/images/credential` | registry credential | `interface.go:52` |
| POST | `/api/v1/images/valid` | `{linkPairs:[...]}` | `interface.go:54`; `types.go:97-99` |
| POST | `/api/v1/images/description` | `{id,description}` | `interface.go:55`; `types.go:101-104` |
| POST | `/api/v1/images/deleteimage` | `{idList:[uint]}` | `interface.go:56`; `types.go:72-74` |
| POST | `/api/v1/images/type` | `{id,taskType}` | `interface.go:57`; `types.go:106-109` |
| POST | `/api/v1/images/tags` | `{id,tags[]}` | `interface.go:59`; `types.go:111-114` |
| POST/DELETE/GET | `/api/v1/images/share` | `ShareImageRequest` / `CancelShareImageRequest` / `?imageID=` | `interface.go:62-64`; `types.go:116-130` |
| GET | `/api/v1/images/user`, `/account` | share targets | `interface.go:65-66` |
| POST | `/api/v1/images/arch` | `{id,archs}` | `interface.go:68` |
| **admin** GET | `/api/v1/admin/images/image`, `/kaniko`, `/getbyname` | | `interface.go:72-74` |
| **admin** POST/DELETE | `/api/v1/admin/images/cudabaseimage[/{id}]`, `/change/{id}`, `/deleteimage`, `/remove`, `/type`, `/description`, `/tags`, `/arch` | | `interface.go:75-83` |

Build request bodies (`image/types.go:11-45`) — note the short JSON keys:

```json
// POST /api/v1/images/kaniko   (pip / apt)
{ "image": "harbor.example.com/base/pytorch:2.4-cuda12",
  "requirements": "transformers==4.44\nvllm", "packages": "vim curl",
  "description": "vllm env", "name": "vllm", "tag": "v1",
  "tags": ["llm"], "template": "", "archs": ["linux/amd64"] }

// POST /api/v1/images/dockerfile
{ "description": "...", "dockerfile": "FROM ...\nRUN ...",
  "name": "img", "tag": "v1", "tags": [], "template": "", "archs": ["linux/amd64"],
  "volumeMounts": [{"type":1,"subPath":"user","mountPath":"/home/alice"}] }

// POST /api/v1/images/envd
{ "description": "...", "envd": "...", "name": "img", "tag": "v1",
  "python": "3.11", "base": "ubuntu:22.04", "tags": [], "template": "",
  "buildSource": "envd", "archs": ["linux/amd64"] }
```

Build creation requires the `imageBuild` user-ban capability
(`handler.RequireUserBanCapability(..., UserBanCapabilityImageBuild)`, `build.go:34`).

### 4.6 Datasets

Registration `handler/dataset.go:51` (public), `:55-69` (protected), `:73-77` (admin).

| Method | Path | Body / params | Code |
|---|---|---|---|
| GET | `/api/v1/dataset/mydataset` | list mine | `:55` |
| GET | `/api/v1/dataset/detail/{datasetId}` | | `:68` |
| POST | `/api/v1/dataset/create` | `DatasetReq` | `:62`, `:275-284` |
| POST | `/api/v1/dataset/update` | `DatasetReq` (+ id semantics in handler) | `:69` |
| DELETE | `/api/v1/dataset/delete/{id}` | | `:63` |
| GET | `/api/v1/dataset/{datasetId}/users`, `/usersIn`, `/usersNotIn` | | `:56-58` |
| GET | `/api/v1/dataset/{datasetId}/queues`, `/queuesIn`, `/queuesNotIn` | | `:59-61` |
| POST | `/api/v1/dataset/share/user`, `/share/queue` | share | `:64-65` |
| POST | `/api/v1/dataset/cancelshare/user`, `/cancelshare/queue` | | `:66-67` |
| **public** GET | `/api/dataset/source-logo/{sourceId}` | logo bytes | `:51` |
| **admin** GET | `/api/v1/admin/dataset/alldataset` | | `:73` |
| **admin** POST | `/api/v1/admin/dataset/share/{user,queue}`, `/cancelshare/{user,queue}` | | `:74-77` |

`DatasetReq` (`dataset.go:275-284`):

```json
{ "name": "imagenet-1k", "url": "dataset/public/imagenet", "describe": "ILSVRC2012",
  "type": "dataset", "ispublic": false, "tags": ["vision"], "weburl": "https://…", "editable": false }
```

### 4.7 Filesystems / volumes — served by **storage-server**, not the Go API

Prefix `/api/ss` (ingress → `webdav-service:7320`). Auth is a manual `Bearer` check inside each
handler (`backend/internal/storage/file.go:63-78`), not the shared middleware.

| Method | Path | Notes | Code |
|---|---|---|---|
| GET | `/api/ss/files`, `/api/ss/files/{path...}` | my spaces listing | `storage/file.go:869-870` |
| GET | `/api/ss/rwfiles[/{path...}]` | only writable spaces | `file.go:871-872` |
| GET | `/api/ss/admin/files[/{path...}]` | all spaces (admin) | `file.go:873-874` |
| GET | `/api/ss/download/{path...}` | download | `file.go:875` |
| POST | `/api/ss/upload/{path...}` | multipart upload | `file.go:876` |
| DELETE | `/api/ss/delete/{path...}` | delete | `file.go:877` |
| GET | `/api/ss/userspace`, `/api/ss/queuespace` | space roots | `file.go:878-879` |
| GET | `/api/ss/dataset/{id}[/{path...}]` | dataset browsing | `file.go:880-881` |
| POST | `/api/ss/move/{path...}` | move within a space | `storage/dataset.go:327` |
| POST | `/api/ss/datasets/{id}/move`, `/api/ss/datasets/restore` | dataset/model move + restore | `dataset.go:328-329` |
| PUT / MKCOL / PROPFIND / PROPPATCH | `/api/ss[/{path...}]` | raw WebDAV (`webdav.Dir(root)`) | `storage/router.go:8-19` |

Quota-related endpoints live on the **main** backend:

| Method | Path | Response | Code |
|---|---|---|---|
| GET | `/api/v1/storage/capabilities` | `{quota_enabled, usage_readable, quota_readable}` | `handler/storage.go:101` |
| GET | `/api/v1/storage/dirsize/{path...}` | `{size, unit, formatted}` | `storage.go:102` |
| GET | `/api/v1/storage/my-quota` | `{space_quota, space_quota_formatted}` | `storage.go:103` |
| GET | `/api/v1/storage/verify` | `{userId, rootPath, permission}` (from `jwttoken.go`) | `handler/jwttoken.go:30-31, 62-96` |
| **admin** GET | `/api/v1/admin/storage/capabilities`, `/user-spaces` | | `storage.go:107-108` |
| **admin** POST | `/api/v1/admin/storage/user-spaces/refresh` | | `storage.go:109` |
| **admin** PUT | `/api/v1/admin/storage/user-spaces/{user}/quota` | | `storage.go:110` |

Internal-only (storage-server, `CRATER_STORAGE_MODE=quota-agent` or full):
`/internal/storage/{capabilities,usage,quota}` guarded by `X-Crater-Internal-Token`-style header
(`storage/quota.go:23-53`) — not usable by a browser client.

### 4.8 Statistics, approvals, model downloads, config, misc

| Method | Path | Notes | Code |
|---|---|---|---|
| GET | `/api/v1/statistics`, `/api/v1/statistics/rankings` | user stats | `handler/statistics.go:38-39` |
| **admin** GET | `/api/v1/admin/statistics`, `/rankings` | | `statistics.go:43-44` |
| GET | `/api/v1/approvalorder` | my orders (paged) | `handler/approvalorder.go:51` |
| GET/POST/PUT/DELETE | `/api/v1/approvalorder/{id}` | CRUD | `approvalorder.go:52-55` |
| GET | `/api/v1/approvalorder/name/{name}` | | `approvalorder.go:56` |
| **admin** GET | `/api/v1/admin/approvalorder`, `/summary` | | `approvalorder.go:61-62` |
| **admin** PUT | `/api/v1/admin/approvalorder/{id}/review`, `/{id}/approve-and-lock`, `/check` | approve / lock job | `approvalorder.go:64-66` |
| POST | `/api/v1/model-download/models/download` | create download task | `handler/modeldownload.go:84` |
| GET | `/api/v1/model-download/models/downloads` | paged list | `modeldownload.go:85` |
| GET | `/api/v1/model-download/models/downloads/summary` | | `modeldownload.go:86` |
| GET | `/api/v1/model-download/models/downloads/{id}` | | `modeldownload.go:87` |
| GET | `/api/v1/model-download/models/downloads/{id}/logs` | log snapshot | `modeldownload.go:88` |
| POST | `/api/v1/model-download/models/downloads/{id}/{retry,pause,resume}` | | `modeldownload.go:89-91` |
| DELETE | `/api/v1/model-download/models/downloads/{id}` | | `modeldownload.go:92` |
| GET | `/api/v1/system-config/billing` | billing enabled | `handler/system_config.go:51` |
| GET | `/api/v1/system-config/model-download-limit` | | `system_config.go:52` |
| **admin** GET/PUT/DELETE | `/api/v1/admin/system-config/llm` | LLM config | `system_config.go:57-60` |
| **admin** GET/PUT | `/api/v1/admin/system-config/{gpu-analysis,scheduler-extender,model-download-limit,pod-bandwidth,billing}` | | `system_config.go:62-72` |
| **admin** POST | `/api/v1/admin/system-config/billing/{reconcile,reset-all,extra-balance-all}` | | `system_config.go:73-75` |
| **admin** GET/DELETE | `/api/v1/admin/operation-logs` | audit log | `operations/operation_log.go:42-43` |
| **admin** GET/PUT/POST | `/api/v1/admin/gpu-analysis[/{id}/review]`, `/trigger/{pod,job,all-jobs}`, `/{id}/confirm-stop` | | `handler/gpu_analysis.go:56-64` |
| **public** GET | `/api/metrics` | Prometheus text (platform gauges only: `completed_jobs_total`, `running_jobs_total`) | `handler/metrics.go:27-29, 66-80` |
| **public** GET | `/api/cli/compatibility` | `{apiVersion, minSupportedCliApiVersion, appVersion, shortCommitSHA, buildType, buildTime}` | `handler/cli_compatibility.go:38-40, 43-72` |
| **public** GET | `/api/tensorboard/auth` | ingress auth callback | `tensorboard/tensorboard.go:61` |
| GET/POST/DELETE | `/api/v1/tensorboard[/{id}]`, `/source/{jobName}`, `/{id}/access` | TensorBoard panels (cookie on `/access`) | `tensorboard.go:65-69` |

### 4.9 Internal agent service endpoints (NOT user JWT)

`handler/agent.go:78-90` mounts these on the **public** group but they require a service token:

| Method | Path | Auth |
|---|---|---|
| POST | `/api/agent/llm/chat/completions` | internal token (`Authorization: Bearer <internal>`) |
| GET | `/api/agent/jobs`, `/api/agent/jobs/{name}/diagnostic`, `/api/agent/job-diagnostics`, `/api/agent/jobs/{name}/scheduling-diagnosis`, `/api/agent/nodes`, `/api/agent/nodes/{name}/capacity`, `/api/agent/capacity` | `X-Crater-Agent-Internal-Token` + `X-Crater-Agent-Context` |
| POST | `/api/agent/runs/{id}/complete` | internal |
| GET | `/api/v1/agent/availability` | user JWT (protected, `agent.go:96`) |
| GET/PUT/DELETE | `/api/v1/agent/llm-config` | user JWT (`agent.go:97-99`) |
| POST | `/api/v1/agent/llm-config/test` | user JWT (`agent.go:100`) |
| POST | `/api/v1/agent/chat`, `/api/v1/agent/title` | user JWT (`agent.go:104-105`) |
| GET/POST/PUT/DELETE | `/api/v1/agent/conversations[/{id}][/messages]`, `/{id}/cancel`, `/{id}/tool-output` | user JWT (`agent.go:110-115`) |
| **admin** GET | `/api/v1/admin/agent/{subjects,conversations}`, `/conversations/{id}/messages` | admin (`agent.go:124-126`) |

Verification: `getInternalAgentClaims` compares the `Authorization: Bearer` value against
`service.AgentInternalTokenEnv` and parses `X-Crater-Agent-Context`
(`handler/agent_diagnostic.go:26-40`; token source `handler/agent.go:58`).

---

## 5. Streaming surfaces and headless usability

### 5.1 WebSockets

| Purpose | URL | Auth | Headless? |
|---|---|---|---|
| Container terminal | `wss://host/api/v1/websocket/namespaces/{ns}/pods/{pod}/containers/{ctr}/terminal` | `?token=` (browser) or Bearer header | yes — any WS client; JSON frames `{op:"stdin"` or `"resize"`, data, cols, rows}` (raw stdout comes back as plain text frames, `handler/tool/websocket.go:70-140`) |
| Job exec | `wss://host/api/v1/vcjobs/{name}/exec?pod=&container=` | Bearer header (subprotocol `crater.exec.v1`) | yes with a real WS client; needs the subprotocol or the server returns 400 (`handler/vcjob/exec.go:105-108`) |
| Admin exec | `wss://host/api/v1/admin/vcjobs/{name}/exec` | Bearer header **required**; sends `X-Crater-Exec-Scope: admin` | yes |

The browser opens the terminal socket via `frontend/src/services/terminal-session.ts:16-36`
(encodes namespace/pod/container, force `wss:` on https, appends `?token=`).
Crucially it first calls `GET /api/v1/auth/check` to obtain a freshly-valid token
(`session-client.ts:223-232`) — a headless client should do the same.

Terminal handler runs `sh -c "bash || sh"` with TTY (`handler/tool/websocket.go:174`) and
performs **no** job-ownership check beyond authentication — treat it as a privileged surface.

### 5.2 Log streaming

`/api/v1/namespaces/.../log/stream` is **chunked HTTP with base64-encoded lines**, not SSE.
Headless recipe:

```bash
curl -N -H "Authorization: Bearer $TOKEN" -H 'Accept: application/octet-stream' \
  "$BASE/api/v1/namespaces/$NS/pods/$JOB/containers/$CTR/log/stream?timestamps=false" \
  | while IFS= read -r line; do printf '%s' "$line" | base64 -d; done
```

A **snapshot** is the non-stream sibling (`?tailLines=500&previous=false`), returning base64 in
`data`; `frontend/src/services/api/tool.ts:52-60` treats it as `IResponse<string>`.

### 5.3 No SSE anywhere

No `text/event-stream` producer or `EventSource` consumer exists in backend or frontend.
Everything streaming is either WebSocket or chunked HTTP.

### 5.4 Cookies

Only one: `POST /api/v1/tensorboard/{id}/access` sets a SameSite=Strict cookie scoped to the
TensorBoard ingress path (`handler/tensorboard/tensorboard.go:86-110`). Nothing else uses
cookies, so a Bearer-only client never needs cookie state.

### 5.5 Metrics

There is no per-job metrics API. Two sources:

1. **`profileData` inside `GET /api/v1/vcjobs/{name}/detail`** — aggregate stats
   (`cpu_usage_avg/max/std`, `cpu_mem_*`, `gpu_util_*`, `sm_active_*`, `sm_occupancy_*`,
   `dram_util_*`, `pcie_tx/rx_*`, `gpu_mem_*`, …; full list in
   `frontend/src/services/api/vcjob.ts:358-455`). Stored server-side in the job row
   (`job.ProfileData`, `handler/vcjob/vcjob.go:1025-1029`).
2. **Grafana dashboards** — embedded iframes; URLs come from the static
   `frontend/public/config.json` (`grafana.overview/node/job/user`), not from the API
   (`frontend/src/utils/store/config.ts:22-66`). Behind a separate host
   (`ingress-grafana-proxy.yaml`). Not headless-friendly, and not part of the REST surface.
3. `/api/metrics` is **platform** Prometheus text (2 job gauges), unauthenticated.

---

## 6. Version prefix differences and frontend/backend discrepancies

### 6.1 Prefix summary

| Layer | Base | Example |
|---|---|---|
| Backend constants | `api`, `api/v1`, `api/v1/admin` | `backend/pkg/constants/const.go:3-7` |
| Backend Swagger | `BasePath = "/api"`, annotations written as `/v1/...`, `/auth/login`, `/cli/compatibility`, `/metrics` | `backend/internal/route.go:36` |
| Frontend ky client | `baseURL = \`${apiBase ?? ''}/api\`` then `apiV1Get` prepends `v1/` | `frontend/src/services/client.ts:36, 329-348` |
| Frontend public calls (login etc.) | `apiClient.post('auth/login')` — **no** `v1` | `frontend/src/services/api/auth.ts:124` |
| Frontend switch | explicit `v1/auth/switch` | `auth.ts:183-185` |
| Storage | `/api/ss` (separate service) | `frontend/src/services/api/file.ts:32-41` |
| CLI | hard-coded `/api/v1/...` table | `cli/internal/api/paths.go:5-47` |

So: **`/api` is the front door, `/api/v1` is the versioned API, `/api/auth/*` is an
unversioned public island, `/api/ss` is a different server.** Swagger annotations are
inconsistent with reality in places (e.g. `@Router /auth/login` for a real
`/api/auth/login`; `@Router /v1/token/verify` for a real `/api/v1/storage/verify`
in `handler/jwttoken.go:60`) — trust the route registrations, not the annotations.

### 6.2 Verified disagreements / traps

| # | Issue | Backend | Frontend | Impact |
|---|---|---|---|---|
| 1 | Signup body key | expects `username` (`handler/auth.go:1038`) | `ISignup.userName` (`frontend/src/services/api/auth.ts:33-37`), posted verbatim (`:108-113`) | **Native signup always fails validation**;[^1] login is unaffected |
| 2 | Delete job response type | `data: null` (`vcjob.go:470`) | typed `IResponse<string>` (`frontend/src/services/api/vcjob.ts:586`) | type-only; no runtime break |
| 3 | `/images/available?type=` | `type` never bound (`image/image.go:75-89`), though `ListAvailableImageRequest.Type` is `required` (`types.go:85-87`) | always sends `?type=` (`vcjob.ts:625`) | param silently ignored; the flag is dead |
| 4 | `VolumeMount` TS type | `{type, datasetID, subPath, mountPath}` (`internal/util/volumes.go:32-37`) | interface omits `type`/`datasetID` (`vcjob.ts:478-481`) but the zod schema and forms supply them (`utils/form.ts:138-145`, `jupyter-job.tsx:303-308`) | type-only |
| 5 | `v1/aitask/get` | no such route (no `aitask` manager registered) | called by `frontend/src/services/api/ai-task.ts:122` | **dead call**; would 404 |
| 6 | Events path shape | `vcjobs/{n}/event`, `aijobs/{id}/event`, but `spjobs/{n}/events` | uses `apiJobGetEvent` → `/event` (`vcjob.ts:619`) | spjobs browser clients use `/event`; backend exposes `/events` |
| 7 | `apiGetFiles` vs `apiGetRWFiles` | both take a raw path after the prefix | first runs `encodeURIComponent` over the whole path (slashes → `%2F`), second does not (`file.ts:32-38`) | cosmetic only: Go decodes `%2F` back to `/` in `URL.Path`, so both resolve identically |
| 8 | Phase vs status | `status` (raw) and `phase` (UI) are separate filters (`list.go:158-166`) | UI "status" maps to `phase`; `sort=status`→`phase` (`vcjob.ts:181-184, 295-305`) | sending `status=Running` filters differently than `phase=Running` |
| 9 | `waitMinitues` typo | struct field spelled `waitMinitues` (`pkg/cleaner/clean_waiting.go:22`) | sends `waitMinitues` (`vcjob.ts:708`) | consistent, but surprises external clients |
| 10 | Job-template update | path `{id}` is ignored; body `id` is authoritative (`jobtemplate.go:42, 292-330`) | sends both (`jobtemplate.ts:70-72`) | external clients must put `id` in the body |
| 11 | `/vcjobs/all` authorization | any authenticated user (`vcjob.go:86`) | used by the "all jobs" page for regular users | cluster-wide job metadata is readable by all users |
| 12 | Pod log snapshot authorization | none (`log.go:113-151`) | — | any authenticated user who knows ns/pod can read logs |
| 13 | Terminal authorization | authentication only, no job ownership (`tool/websocket.go:137-190`) | — | privileged surface; skill should treat as admin-equivalent |
| 14 | Admin exec through query token | refused — header required (`exec.go:90-96`) | n/a | CLI-only feature |

[^1]: `frontend/src/routes/auth/-components/signup-form.tsx:64-67` builds
`{ userName: values.username, password }`, `frontend/src/services/api/auth.ts:108-113` posts it
verbatim to `auth/signup`, and `handler/auth.go:1037-1049` binds `username`/`password` with
`binding:"required"`. The key mismatch makes the required-field check fail → HTTP 400.
Marked as a real defect; not runtime-verified here.

### 6.3 Version / compatibility probe

`GET /api/cli/compatibility` (public, no auth) is the cheapest way to fingerprint a deployment:

```json
{ "code": 0, "msg": "", "data": {
  "apiVersion": 1, "minSupportedCliApiVersion": 1,
  "appVersion": "v1.4.0", "shortCommitSHA": "a1b2c3d",
  "buildType": "release", "buildTime": "2026-02-01T00:00:00Z" } }
```

---

## 7. Marked uncertainties

| Item | Why uncertain |
|---|---|
| `GET /api/v1/nodes` exact JSON | returns a `nodeClient` wrapper struct I did not trace to its definition |
| `GET /api/v1/vcjobs/{name}/billing` and `/vcjobs/billing*` response fields | handler internals not read line-by-line; treat shape as unknown |
| `GET /api/v1/images/image` / `/kaniko` full page envelope | "supplying page or page_size returns a page; omitting both preserves the legacy wrapper" (`image.go:1199-1207`) — **both** shapes exist; assume `Page` when you send paging params |
| `DatasetReq` update semantics (`POST /dataset/update`) | no `id` field in `DatasetReq`; the id presumably arrives elsewhere (query/body variant) — not confirmed |
| `POST /api/v1/context/email/update` body | `CheckCodeReq` is declared (`context.go:73-76`) but the handler binding was not read |
| `permission` values in `/api/v1/storage/verify` | Go type is `FilePermission` int (1..3) sourced from `UserAccount.Role`, which is a different enum — semantic mapping unverified |
| `profileData` population path and freshness | comes from a DB JSON column written by a separate profiling controller; refresh cadence unknown |
| Whether `sysAdminEnabled` + non-admin returns 400 or 403 | docs say 403 in annotations (`jupyter.go:41`), but the check is inside `GenerateCustomPodSpec`/capability helper — exact code unverified |

---

## 8. Headless quick reference (curl)

```bash
BASE=https://crater.example.com
TOKEN=$(curl -s -X POST $BASE/api/auth/login -H 'Content-Type: application/json' \
  -d '{"auth":"ldap","username":"alice","password":"…"}' | jq -r .data.accessToken)
AUTH="Authorization: Bearer $TOKEN"

# who am I + version
curl -s $BASE/api/auth/check -H "$AUTH" | jq '.data.user, .data.version'

# project/queue + quota + accelerator inventory
curl -s $BASE/api/v1/accounts -H "$AUTH" | jq '.data'
curl -s $BASE/api/v1/context/quota -H "$AUTH" | jq '.data'
curl -s "$BASE/api/v1/resources?withVendorDomain=true" -H "$AUTH" | jq '.data'

# is sysAdmin allowed for me?
curl -s $BASE/api/v1/context/job-permissions -H "$AUTH" | jq '.data'

# create a Jupyter job
curl -s -X POST $BASE/api/v1/vcjobs/jupyter -H "$AUTH" -H 'Content-Type: application/json' -d '{
  "name":"alice-playground",
  "resource":{"cpu":"4","memory":"16Gi","nvidia.com/A100":"1"},
  "image":{"imageLink":"harbor.example.com/alice/jupyter:2026-01","archs":["linux/amd64"]},
  "volumeMounts":[{"type":1,"subPath":"user","mountPath":"/home/alice"}],
  "envs":[],"selectors":[],"alertEnabled":false,"template":"","forwards":[]
}'

# find it (name is server-generated -> search by display name)
curl -s -G $BASE/api/v1/vcjobs -H "$AUTH" --data-urlencode 'search=alice-playground' | jq '.data.items[0].jobName'

# detail / events / pods / yaml / template
curl -s $BASE/api/v1/vcjobs/$JOB/detail   -H "$AUTH" | jq '.data.status, .data.resources'
curl -s $BASE/api/v1/vcjobs/$JOB/event    -H "$AUTH" | jq '.data | length'
curl -s $BASE/api/v1/vcjobs/$JOB/pods     -H "$AUTH" | jq '.data[0]'
curl -s $BASE/api/v1/vcjobs/$JOB/template -H "$AUTH" | jq -r '.data'

# logs (snapshot, then stream)
curl -s "$BASE/api/v1/namespaces/$NS/pods/$JOB/containers/$CTR/log?tailLines=200" -H "$AUTH" \
  | jq -r '.data' | base64 -d

# "stop" == delete
curl -s -X DELETE $BASE/api/v1/vcjobs/$JOB -H "$AUTH" | jq .
```

Pagination, always: `?page=1&page_size=20&sort=-createdAt&search=&phase=Running&job_type=jupyter`.
Check `data.total` and stop when `page * page_size >= total`.
