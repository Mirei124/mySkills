# Crater platform — user-facing workflow map (for automation)

Source of truth read: local checkout at `crater/` (RAIDS Lab, Kubernetes + Volcano).
Primary sources are the **user guide pages** under `crater/website/content/docs/user/`.
Where the docs only contain screenshots (notably the job creation forms) or omit a value,
the exact label/endpoint was taken from the frontend i18n catalogue
(`crater/frontend/src/i18n/locales/{zhCN,enUS}/translation.json`) and the backend route
registration (`crater/backend/internal/route.go` + `crater/backend/internal/handler/**`),
and is marked **[code]**.

Language convention in the docs tree: the **un-suffixed** file is Chinese
(`.md`/`.mdx`), and `.en.*`, `.jp.*`, `.ko.*` are translations. Site URL pattern is
`<websiteBase>/docs/user/<page>`; Chinese docs live at `/zh/docs/user/...`
(confirmed by `crater/frontend/src/components/button/docs-button.tsx` and the link in
`crater/website/content/docs/user/image/upload.mdx`).

---

## 0. Documentation map

| Topic | File (repo path) | EN variant | Rendered path |
|---|---|---|---|
| User guide index, pagination/status-filter semantics | `crater/website/content/docs/user/index.mdx` | `index.en.mdx` | `/docs/user` |
| Login / access, registration, VPN | `crater/website/content/docs/user/quick-start/login.mdx` | `login.en.mdx` | `/docs/user/quick-start/login` |
| User & account (queue) concept + CLI account switching | `crater/website/content/docs/user/quick-start/user-account.mdx` | `user-account.en.mdx` | `/docs/user/quick-start/user-account` |
| Interactive jobs (Jupyter Lab / Web IDE) | `crater/website/content/docs/user/quick-start/interactive.md` | `interactive.en.md` | `/docs/user/quick-start/interactive` |
| Custom / batch jobs (single-node training) | `crater/website/content/docs/user/quick-start/batchprocess.md` | `batchprocess.en.md` | `/docs/user/quick-start/batchprocess` |
| Job templates (share/clone configs) | `crater/website/content/docs/user/quick-start/jobtemplate.md` | `jobtemplate.en.md` | `/docs/user/quick-start/jobtemplate` |
| File system (public / account / user space) | `crater/website/content/docs/user/file/file.md` | `file.en.md` | `/docs/user/file/file` |
| Datasets (read-only mounts, ModelScope/HF download) | `crater/website/content/docs/user/file/dataset.md` | `dataset.en.md` | `/docs/user/file/dataset` |
| Models | `crater/website/content/docs/user/file/model.md` | `model.en.md` | `/docs/user/file/model` |
| Shared files (read-write share) | `crater/website/content/docs/user/file/sharefile.md` | `sharefile.en.md` | `/docs/user/file/sharefile` |
| Download quota (models/datasets) | `crater/website/content/docs/user/file/download-quota.md` | `download-quota.en.md` | `/docs/user/file/download-quota` |
| Image list, sharing, import, validity check | `crater/website/content/docs/user/image/imageList.mdx` | `imageList.en.mdx` | `/docs/user/image/imageList` |
| Image build (Python+CUDA / base image / Dockerfile / Envd) | `crater/website/content/docs/user/image/imageCreate.mdx` | `imageCreate.en.mdx` | `/docs/user/image/imageCreate` |
| Image snapshot from a running Jupyter job | `crater/website/content/docs/user/image/imageSave.mdx` | `imageSave.en.mdx` | `/docs/user/image/imageSave` |
| Push a local image via Harbor credentials | `crater/website/content/docs/user/image/upload.mdx` | `upload.en.mdx` | `/docs/user/image/upload` |
| SSH into a container | `crater/website/content/docs/user/toolbox/ssh/ssh-func.md` | `ssh-func.en.md` | `/docs/user/toolbox/ssh/ssh-func` |
| VSCode Remote-SSH into a Jupyter container | `crater/website/content/docs/user/toolbox/ssh/vscode-ssh.md` | `vscode-ssh.en.md` | `/docs/user/toolbox/ssh/vscode-ssh` |
| External access: Ingress rules | `crater/website/content/docs/user/toolbox/external-access/ingress-rule.md` | `ingress-rule.en.md` | `/docs/user/toolbox/external-access/ingress-rule` |
| External access: NodePort rules | `crater/website/content/docs/user/toolbox/external-access/nodeport-rule.md` | `nodeport-rule.en.md` | `/docs/user/toolbox/external-access/nodeport-rule` |
| Web terminal | `crater/website/content/docs/user/toolbox/web-terminal.md` | `web-terminal.en.md` | `/docs/user/toolbox/web-terminal` |
| Logs & diagnostics (events, pod logs) | `crater/website/content/docs/user/toolbox/logger.md` | `logger.en.md` | `/docs/user/toolbox/logger` |
| TensorBoard panels | `crater/website/content/docs/user/toolbox/tensorboard-panels.md` | `tensorboard-panels.en.md` | `/docs/user/toolbox/tensorboard-panels` |
| CLI (exec / ssh / logs / job ops) | `crater/website/content/docs/user/toolbox/cli.md` | `cli.en.md` | `/docs/user/toolbox/cli` |
| Crater-Agent (in-platform assistant) | `crater/website/content/docs/user/crater-agent.mdx` | `crater-agent.en.mdx` | `/docs/user/crater-agent` |
| Troubleshooting: Jupyter fails to start | `crater/website/content/docs/user/problems/jupyter-failed.mdx` | `jupyter-failed.en.mdx` | `/docs/user/problems/jupyter-failed` |
| Troubleshooting: migrating Conda env from Slurm | `crater/website/content/docs/user/problems/reuse-env.mdx` | `reuse-env.en.mdx` | `/docs/user/problems/reuse-env` |

Admin docs (deployment, queues, charts) are separate and out of scope:
`crater/website/content/docs/admin/**`.

---

## 1. Platform access & login

Doc: `crater/website/content/docs/user/quick-start/login.mdx` (+ `.en.mdx`).

### Login modes (no OAuth / OIDC anywhere)

| Mode | Who | Flow | Notes |
|---|---|---|---|
| **LDAP** (default) | Lab members with a unified directory account | POST credentials → LDAP bind → auto-provision in Crater DB (UID/GID fetched from LDAP attrs or external UID service) → default queue permissions → JWT | Auto-registration + attribute sync (email, nickname) on every login. Label: `LDAP 登录与注册` / "LDAP Login & Registration". |
| **Platform account** (`normal`) | Manually registered or admin-issued account | Username+password checked against Crater DB with **bcrypt** → user status must be Active → JWT | Label: `平台登录` / "Platform Login". Cannot be used to log into an LDAP identity. |
| **Self-registration** | New users, only if admin enabled `允许自主注册` | Username+password → uniqueness check → default **UID/GID 1001** → create user record → init user space → attach default public queue → auto-login | Label: `平台注册` / "Platform Registration". Disabled → "self-registration forbidden". |

Legacy ACT API **token login is removed**: the backend rejects a non-empty `token`
with "Legacy token login is no longer supported" (`crater/backend/internal/handler/auth.go`).

### Endpoints [code: `crater/backend/internal/handler/auth.go`, `crater/backend/internal/route.go`]

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/auth/mode` | Which methods are enabled: `enableLdap`, `ldapAlias`, `ldapHelp`, `enableNormalLogin`, `enableNormalRegister` |
| POST | `/api/auth/login` | Body `{"auth":"ldap"\|"normal","username":...,"password":...}` → `{accessToken, refreshToken, context, user}` |
| GET | `/api/auth/check` | Returns `{context, user, version}`; `context` = `{queue, roleQueue, rolePlatform, accessQueue, accessPublic, space}` |
| POST | `/api/auth/signup` | Self-registration (gated by `enableNormalRegister`) |
| POST | `/api/auth/refresh` | Refresh token → new access/refresh pair (CLI retries once on 401/40101) |
| POST | `/api/v1/auth/switch` | Body `{"queue":"<account name>"}` → re-issues a token scoped to that account |
| GET | `/healthz` | Liveness (unauthenticated) |
| GET | `/swagger/*any` | Swagger UI, `BasePath=/api` (annotations exist on every handler; no auth) |

* API base prefixes: `api` (public), `api/v1` (protected, JWT), `api/v1/admin` (JWT + admin role)
  — `crater/backend/pkg/constants/const.go`, `route.go`.
* Auth is a **JWT bearer token** in `Authorization` (Swagger declares `@Security Bearer`).
  No cookie/session-based API auth, no OAuth provider config in the repo.
* Web UI route for login is `/auth` (`crater/frontend/src/routes/auth`). In the browser the
  token pair is persisted in **`localStorage["crater-auth-session"]`** as
  `{accessToken, refreshToken, generation}` and sent as `Authorization: Bearer <accessToken>`
  (`crater/frontend/src/services/auth-session.ts`, `session-client.ts`). See
  `frontend-notes.md` in this directory for the full browser-side detail.

### Network prerequisites (documented)

* Off-campus access to the ACT GPU cluster requires the university VPN. The upstream
  docs name the VPN portal and a fallback address; they are intentionally not repeated
  here because they refer to the public ACT deployment, not the lab instance. Follow
  the login doc's "常见问题" / "Common Issues" page if off-campus access is needed.

### CLI login [code: `crater/cli/docs/COMMANDS.md` §3]

```
crater auth login --platform https://<host> --mode ldap|normal --username U --password P
crater auth ls | switch | rm | logout          # saved identities in state.json (0600)
```
Composite identity key is `(PlatformURL, Username, Mode)`; the login stores access **and**
refresh tokens. `--json` returns `user` without tokens.

---

## 2. Interactive jobs (Jupyter Lab / Web IDE)

Docs: `crater/website/content/docs/user/quick-start/interactive.md`,
`.../toolbox/ssh/*.md`, `.../toolbox/external-access/*.md`,
`.../toolbox/web-terminal.md`.
UI routes [code]: `/portal/jobs/new/jupyter-job`, `/portal/jobs/new/webide-job`;
lists at `/portal/jobs/inter`.

### Entry points

* **平台概览 / Platform Overview** → `新建 Jupyter Lab` / "New Jupyter Lab".
* **我的作业 → 交互式作业 / My Jobs → Interactive Jobs** → `新建` split-button with
  `Jupyter Lab 作业` and `Web IDE 作业` [code: `crater/frontend/src/components/job/new-job-button.tsx`].

### Creation form fields

The docs list them loosely ("作业名称、作业资源、容器镜像、数据挂载、环境变量、其他选项");
the exact labels below are from the form component + i18n catalogue.

| Section (zh / en) | Field label (zh / en) | JSON path in exported config | Notes |
|---|---|---|---|
| 基本设置 / Basic | **作业名称** / Job name | `jobName` | required; names may repeat; **max 40 chars** (`crater/frontend/src/utils/form.ts`) |
| | **CPU (核数)** / CPU (cores) | `task.resource.cpu` | required, ≥0, integer |
| | **内存 (GiB)** / Memory | `task.resource.memory` | required, ≥0 |
| | **GPU (卡数)** / GPU count | `task.resource.gpu.count` | default 0; max per-model limit shown in tooltip |
| | **GPU 型号** / GPU Model | `task.resource.gpu.model` | resource name, e.g. `nvidia.com/a100` |
| | **启用 RDMA** / Enable RDMA + **RDMA 网络拓扑** | `task.resource.network.enabled`, `.model` | when on, CPU/memory limits are ignored; all roles in one job must use the same topology |
| | vGPU 支持 / vGPU 配置 | `task.resource.vgpu.enabled`, `.models[]` | multi-dimension limits (memory, compute) |
| | **容器镜像** / Container Image | `task.image.imageLink` (+ `archs[]`) | picker of public/own/shared images |
| | TENSORBOARD_LOGDIR | `tensorboardLogDir` | default resolved to `/home/<user>/tensorboard-runs/<unique-job-name>`; custom must be absolute |
| **数据挂载** / Data Mounting | **挂载源** / Mount Source + **挂载点** / Mount Point | `volumeMounts[].{type,subPath,datasetID,mountPath}` | tab 文件 / File (type `1`, workspace subPath) and 数据 / Data (type `2`, dataset ID). Defaults to the user home mount, "默认持久化用户主目录，请谨慎修改" |
| **端口转发** (custom web services) | **规则名** / Rule Name + **端口号** / Port number | `forwards[].{type,name,port}` | name: lowercase letters only, 1–20 chars; port 1–65535 |
| **环境变量** / Environment Variables | **变量名** / Variable Name, **变量值** / Variable Value | `envs[].{name,value}` | collapsible card |
| **其他选项** / Other Options | **接收状态通知** / Receive status notifications | `alertEnabled` | e-mail must be verified; notifications on start/success/failure/low-utilization warning+release |
| | **开启CPU绑核** / Enable CPU Pinning | `cpuPinningEnabled` | confirmation dialog warns admins can no longer adjust resources |
| | **目标节点控制** / Target Node Control → 白名单/黑名单 (**Allow/Block List**) | `nodeSelector.{enable,mode,nodes}` | `mode: include\|exclude`; only limits range, no scheduling guarantee |
| | 为本次作业启用 SYS_ADMIN / Enable SYS_ADMIN | `sysAdminEnabled` | **admin-granted eligibility only**, else HTTP 403 |

No shell/command fields in the Jupyter/WebIDE forms — the image entrypoint runs the
platform start script (`/crater-start.sh`); only the *custom* form exposes shell/command.

### Exported/importable job template (documented JSON)

`interactive.md` shows a full exported config; import/export buttons exist on every create
form (`formImportButton` / `formExportButton`). Documented example (abridged):

```json
{
  "version": "20260922",
  "type": "jupyter",
  "data": {
    "jobName": "DL-bench-test",
    "task": {
      "taskName": "training", "replicas": 1,
      "resource": {"cpu": 2, "memory": 8,
        "gpu": {"count": 1, "model": "nvidia.com/a100"},
        "network": {"enabled": false}, "vgpu": {"enabled": false}},
      "image": {"imageLink": "harbor.example.org/crater-images/nvidia-pytorch:24.08-py3",
                "archs": ["linux/amd64"]},
      "shell": "", "command": "", "workingDir": "/home/liuxw24", "ports": []
    },
    "volumeMounts": [{"type": 1, "subPath": "liuxw24", "mountPath": "/home/liuxw24"}],
    "envs": [], "nodeSelector": {"enable": false, "mode": "include", "nodes": []},
    "alertEnabled": true, "cpuPinningEnabled": false, "forwards": []
  }
}
```

> **Doc drift to flag:** `version: "20260922"` is the value the docs were exported with.
> Current frontend constants are `CurrentJobTemplateVersion = '20260922'` and
> `CurrentTensorboardJobTemplateVersion = '20261030'`, and Jupyter/WebIDE/Custom all use
> the **20261030** metadata (`crater/frontend/src/components/form/types.ts`). Import applies
> migrations, so old files still load, but an automation that *generates* templates should
> emit the current version.

### How to open / connect

| Action | Where | Mechanic |
|---|---|---|
| **Jupyter Lab** | Job detail (running) → `Jupyter Lab` button; also the `交互式页面` link in the doc | UI route `/ingress/jupyter/$name` (same-origin proxy). Token API: `GET /api/v1/vcjobs/{name}/token` → `{baseURL, token, podName, namespace, fullURL}` [code: `backend/internal/handler/vcjob/jupyter.go`]; container port **8888** |
| **Code Server (Web IDE)** | Job detail → `Code Server` | UI route `/ingress/webide/$name`; secret API `GET /api/v1/vcjobs/{name}/secret` |
| **Terminal (browser)** | Job detail / pod row → 网页终端 | WebSocket `.../api/v1/websocket/namespaces/{ns}/pods/{pod}/containers/{ctr}/terminal` (`crater/frontend/src/services/terminal-session.ts`); also `crater job exec` |
| **SSH** | Job detail top-right **`SSH 连接`** → dialog with copy-paste Terminal **and VSCode** commands | `POST /api/v1/vcjobs/{name}/ssh` opens SSH and caches `ip:port` in annotation `crater.raids.io/ssh-enabled`; image must ship sshd (official images do), container port **22**, key in `~/.ssh/authorized_keys` |
| **VSCode Remote-SSH** | Needs a **NodePort rule** for port 22, then `Remote.SSH: Connect to Host` with `Host/Port/User/IdentityFile` | NodePort is allocated from **30000–32767**; connect as `{nodeIP}:{nodePort}` |
| **Arbitrary web service** | Port forwarding rules on the job (`forwards`) or, after the fact, job detail → **设置外部访问规则** → **添加 Ingress 规则** / **添加 NodePort 规则** | Ingress path format `crater.example.org/ingress/{userName}-{uuid}` (5-char uuid), stored as pod annotation `ingress.crater.raids.io/<name>` = `{"Name","Port","Prefix"}`; NodePort annotation `nodeport.crater.raids.io/<name>` = `{"name","containerPort","address","nodePort"}` |

Server-side ingress plumbing [code: `backend/internal/service/vcjob/runtime.go`]: when a job
starts, the reconciler creates a dedicated ingress for Jupyter (port 8888) and for WebIDE
(named ingress with a random suffix), then creates **one ingress per entry in `forwards`**
via `CreateForwardIngresses`. So a creation-time port-forward rule is the declarative way to
publish a custom web service; the pod-level Ingress/NodePort rule dialogs are the imperative
equivalent for an already-running job.

Documented constraints / gotchas:

* No shared-storage mounts ⇒ **storage-quota check is skipped** (submit succeeds even if the
  personal dir is full or the quota query fails). With mounts, a quota/usage query failure
  **blocks creation** and suggests retry or removing all mounts — not necessarily a Ceph outage.
* Mounted container temp files are never auto-saved; arrange outputs explicitly.
* Jupyter queuing rule (shown in the form's help panel, `jupyter-job.tsx`):
  **a Jupyter job queued >5 min with no available resources is auto-cancelled.**
* Runtime rules: 2 h of 0 % GPU utilization → warning mail, +30 min of 0 % → **resources
  released**; runtime > 4 days → warning, +1 day without an admin lock → **released**.
* SNAT/`sleep 600;` trick is the documented way to debug a batch container
  (`batchprocess.md`).

---

## 3. Custom / batch jobs (single-node)

Doc: `crater/website/content/docs/user/quick-start/batchprocess.md`
(UI route `/portal/jobs/new/single-job`, list `/portal/jobs/custom`).
Page/label: **自定义作业** / **Custom job** (`jobs.new.singleJob`); page title in form
`新建自定义作业` / "使用自定义作业进行训练、推理等任务".

### Creation form fields

| Section | Label (zh / en) | JSON path | Notes |
|---|---|---|---|
| 基本设置 | **作业名称** / Job name | `jobName` | required, ≤40 chars, may repeat |
| | CPU / Memory / GPU count / GPU model / RDMA / vGPU | `task.resource.*` | identical semantics to Jupyter |
| | **容器镜像** / Container Image | `task.image.*` | public image, own built image, or shared image |
| | **Shell** | `task.shell` | options: `/crater-start.sh` ("bash", 普通用户), `bash` (ROOT), `sh` (ROOT). Default `/crater-start.sh` |
| | **启动命令** / Startup command | `task.command` | textarea; multi-line via `;`; **empty ⇒ image's own entrypoint is used**. Documented example: `cd /mnt/mnist;` newline `python train.py` |
| | **工作目录** / Working directory | `task.workingDir` | required; default `/home/<user>` (persisted); CLI default `/workspace` |
| | TENSORBOARD_LOGDIR | `tensorboardLogDir` | optional absolute path |
| 数据挂载 | Mount source / mount point | `volumeMounts[]` | docs: everything mounts under `/mnt/`; example `cd /mnt/mnist;` to reach an imported folder |
| 端口转发 | Rule name / port | `forwards[]` | for exposing a service |
| 环境变量 | name / value | `envs[]` | |
| 其他选项 | alert / CPU pinning / node control / SYS_ADMIN | as above | |

REST create call [code]: `POST /api/v1/vcjobs/training`, body
`{name, resource, image, shell, command, workingDir, volumeMounts[], envs[],
selectors[], template, alertEnabled, cpuPinningEnabled, sysAdminEnabled, forwards[]}`
(`CreateCustomReq` in `backend/internal/handler/vcjob/custom.go`; `workingDir` and `image`
are `binding:"required"`).

### Scheduling / queue

* There is **no queue picker in the job form**. The queue is the **currently selected
  account**; switching accounts in the sidebar re-issues the token and changes
  `context.queue` (`user-account.mdx`; `TeamSwitcher`). Automation must switch account first
  (`POST /api/v1/auth/switch`) and then submit.
* Default account is the low-priority public queue `default`; high-priority accounts are
  created on request and include a storage quota (see the mermaid diagram in
  `user-account.mdx`).
* Backend ensures per-account and per-user Volcano queues exist before creating the job
  (`vcqueue.EnsureAccountQueueExists` / `EnsureUserQueueExists`).
* A scheduler-extender "waiting tolerance" (seconds) is stamped on every submitted job
  (`crater.raids.io/waiting-tolerance-seconds`) — this is the mechanism behind the
  5-minute Jupyter auto-cancel; value is admin-configurable.

### Retry

* No user-facing retry/backoff field. Created pods use `RestartPolicy: Never` for single
  custom jobs and `OnFailure` for PyTorch workers; Volcano `RestartJobAction` is wired in
  the job event handlers [code: `custom.go`, `pytorch.go`]. Automation should re-submit
  (clone) rather than rely on automatic retry.

### Results

* Files written to the container's current working directory under a mounted folder land in
  the user space at the same relative path (documented example: `torch.save(...,
  "mnist_cnn.pt")` next to `train.py`).

---

## 4. Job list / detail: statuses, events, logs, monitoring

Docs: `index.mdx` (list semantics), `logger.md` (events/logs), `interactive.md`
(detail page), `tensorboard-panels.md`.

### Lists

`/portal/jobs/custom` (**自定义作业** / Custom Jobs) and `/portal/jobs/inter`
(**交互式作业** / Interactive Jobs). Columns: 序号 ID, 名称 Name, 类型 Type, 状态 Status,
账户 Account(`queue` header!), 用户 User, 节点 Nodes, 资源 Resources, 优先级 Priority,
分析状态 Analysis Status (GPU-abuse profiling), 创建于/开始于/完成于 Created/Started/Completed
At, plus **累计点数 / accumulated points** only when billing is enabled [code].

Toolbar: search by job name, filters 类型 Type (`jupyter|webide|custom|pytorch|tensorflow|
kuberay|deepspeed|openmpi`) and 状态 Status; status options always shown, including zero-count
options (documented in `index.mdx`), counts computed over all pages for the current
permission/time/search filters; sorting re-orders the whole result set before paging;
same-phase ties sort by created time and job ID descending.

### Statuses (labels + descriptions from `jobs.statuses.*`)

| Internal phase | zh | en | Meaning |
|---|---|---|---|
| `Prequeue` | 待入队 | Waiting to Queue | submitted, waiting for quota/queue conditions |
| `Pending` | 待入队 | Awaiting admission | not yet in queue, waiting for quota/queue conditions |
| `Inqueue` | 排队中 | Queued | in queue, waiting for a node with enough resources |
| `Starting` | 启动中 | Starting | nodes assigned, pulling image / starting containers |
| `Queueing` | 检查配额 | Checking Quota | quota check stage |
| `Running` | 运行中 | Running | running |
| `Restarting` | 重启中 | Restarting | restarting |
| `Completing` | 即将完成 | Completing | completing |
| `Completed` | 已完成 | Completed | finished successfully |
| `Failed` | 失败 | Failed | failed |
| `Aborting` / `Aborted` | 即将中止 / 已中止 | Aborting / Aborted | abort in progress / aborted |
| `Terminating` / `Terminated` | 即将终止 / 已终止 | Terminating / Terminated | terminating / terminated |
| `Deleted` | 已停止 | Stopped | stopped manually, resources released, metadata kept |
| `Freed` | 已释放 | Released | auto-released after being held unused |
| `Preempted` | 被抢占 | Preempted | preempted |
| `Succeeded` | 成功 | Succeeded | succeeded |
| `Unknown` | 未知 | Unknown | unknown |
| group `Waiting` | 等待中 | Pending | union of prequeue/pending + queued + starting |

(`jobs.statuses.*` in `frontend/src/i18n/locales/{zhCN,enUS}/translation.json`.)

### Detail page

Route `/portal/jobs/detail/$name`. Header: job display name, platform job name
(`jobName`, copyable), type badge; fields 账户 Account, 用户 User, 状态 Status, 累计消耗
Accumulated cost, 创建于/开始于/完成于.

Tabs [code: `crater/frontend/src/components/job/detail/index.tsx`]:
**统计信息** Statistics (hidden while running/not started), **基本信息** Basic info (pod table),
**作业配置** Job config (YAML, with a "克隆作业" action), **作业事件** Job events (becomes
**历史事件** when terminated), **相关工单** Related approval orders (only if any),
**基础监控** Basic monitoring (Grafana iframe, `var-job=<jobName>`), **加速卡监控** GPU
monitoring (hidden when no GPU).

* **Events** (`logger.md`): the button shows **events from the last hour**, fetched from the
  cluster so they are English-only; focus on timestamps and on `Warning` events (e.g.
  `PodGroupPending` is expected before scheduling).
* **Logs**: per-pod log viewer in the pod table (`LogsIcon` → `LogDialog`), backed by
  `GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{ctr}/log` and `/log/stream`;
  CLI equivalent `crater job logs <name> [--follow]`.
* **YAML**: `GET /api/v1/vcjobs/{name}/yaml`; **template**: `.../template`.
* **Monitoring**: Grafana links per job (`grafana-dashboards/` in the repo); TensorBoard
  panels are a separate first-class object (see §7).

---

## 5. Lifecycle operations

| Operation | UI (zh / en) | Endpoint [code] | Notes |
|---|---|---|---|
| **Stop / cancel** | List action `停止` (running) or `取消` (queued); detail button **停止作业** / **取消作业**; dialog text `作业 X 将停止，请确认已经保存好所需数据。` | `DELETE /api/v1/vcjobs/{name}` (same call for cancel/stop/delete) | Stopped jobs end up in phase `Deleted`, labelled 已停止 / Stopped, and keep metadata; resources are released |
| **Delete** | `删除` on a finished job; detail shows `删除作业` | `DELETE /api/v1/vcjobs/{name}` | Doc: "所有数据将被清理"; if the row is still metadata-only the UI wording is "will no longer be visible" |
| **Clone / re-submit** | List/detail dropdown **克隆** / Clone | none — navigates to the create route with `?fromJob=<jobName>` | Fields are pre-filled from the source job; user adjusts and submits. Doc: "自动创建了和被克隆作业相同配置的作业". This is the supported substitute for "restart" |
| **Restart** | — | — | **Not exposed to users.** Only the internal Volcano `RestartJobAction` on job event handlers; no HTTP route, no UI button |
| **Save image (snapshot)** | Detail `保存镜像` (Jupyter/Custom, running); Jupyter floating ball → 保存镜像 | `POST /api/v1/vcjobs/{name}/snapshot` | Creates an image-pack task; resulting image description is `Snapshot of XXXX`; admins may cap total size/snapshot count |
| **Toggle alerting** | — | `PUT /api/v1/vcjobs/{name}/alert` | CLI `crater job alert <name>` |
| **SSH on/off** | `SSH 连接` dialog | `POST /api/v1/vcjobs/{name}/ssh` | idempotent, caches ip:port |
| **Lock / keep (extend runtime)** | Job dropdown → lock/keep (portal) | admin routes `lock\|unlock\|keep`; approval flow `admin order approve --lock` | Needed to survive the 4-day runtime reclaim; the portal menu is shown to all users but approval-based locking is still being finished ("暂时隐藏申请锁定功能，工单审批功能不完善" in code) |
| **Bulk stop/delete** | List multi-select → stop/delete handler with a confirmation dialog | per-row DELETE calls | |

Admin-only lifecycle: `crater admin job delete`, `lock|unlock|keep`,
and cleanup jobs (`waiting-jupyter`, `waiting-custom`, `long-running`, `low-gpu`)
under `/api/v1/admin/vcjobs` (`COMMANDS.md` §6).

### Job templates (share a launch configuration)

Doc: `crater/website/content/docs/user/quick-start/jobtemplate.md`; page `/portal/templates`
(**作业模板** / Job Templates).

* Every create form has a **分享配置 / publish** button ("PublishConfigForm") in its top-right
  action group that publishes the current form state as a job template; a Markdown
  **使用说明 / introduction** can be attached and is rendered bottom-left of the template page.
* Templates can be consumed by opening a create form with `?fromTemplate=<id>` — the UI passes
  `fromTemplate` into the create route, and the form is pre-filled (same mechanism as
  `?fromJob=` cloning).
* Only the creator can **更新** (update from template detail) or **删除** (row action) a template;
  the filter box is used to find one's own templates.
* Endpoints: `GET /api/v1/jobtemplate/list`, `POST /api/v1/jobtemplate/create`,
  `GET /api/v1/jobtemplate/{id}`; CLI `crater template ls|get`. Template lists are paged
  server-side (API v11) and the CLI aggregates all pages.

---

## 6. Account / queue / quota / storage

| Page | Route | Doc/code | Content |
|---|---|---|---|
| Account switcher (sidebar header) | any portal page | `user-account.mdx`, `TeamSwitcher` | Dropdown labelled **账户 / Account** listing `queue.nickname`; shows subscription expiry ("有效 / 已过期"). Selecting one calls the switch API and swaps the token; `--json` field is `data.context.queue` |
| 成员管理 / Member | `/portal/account/member` | code | Paged member table (role, access mode, search, sort); editable only when `roleQueue === Admin`; billing actions |
| 卡时统计 / Usage statistics | `/portal/account/statistics` | code | Resource-usage trends for the account |
| 个人面板 / Personal dashboard | `/portal/users/<name>` | sidebar config | Per-user view (jobs, GPU monitoring, shared resources, TensorBoard) |
| 文件系统 / File System | `/portal/files` | `file/file.md` | Spaces 公共 public / 账户 account / 用户 user, quota bar (`totalQuota`, `usedAmount`, `usedPercent`), upload ≤ **1 GB** per file, single-file download only (folders must be archived) |
| Platform overview | `/portal/overview` | `user/index.mdx` | Cluster dashboard (CPU/memory/storage), running/queued jobs, `新建 Jupyter Lab` entry |
| Queue quotas (admin) | `/admin/**` | `COMMANDS.md` | `GET /api/v1/admin/queue-quotas`; setting per-user space quota `PUT /api/v1/admin/storage/user-spaces/:user/quota` — **admin only** |

APIs for automation [code]:

* `GET /api/v1/context/quota` — the quota summary used by the portal (`context.go`).
* `GET /api/v1/context/job-permissions`, `GET /api/v1/context/job-resource-summary`.
* `GET /api/v1/accounts`, `GET /api/v1/accounts/by-name/{name}`,
  `GET /api/v1/accounts/{id}/users`, `.../users/out`, `.../billing/config`, `.../billing/members`.
* `GET /api/v1/storage/my-quota` (storage manager), `GET /api/v1/storage/capabilities`.
* `GET /api/v1/resources` (GPU/accelerator resource names + unit prices),
  `GET /api/v1/resources/{id}/networks`, `.../vgpu`.
* `GET /api/v1/queue-quota...` (admin) and `GET /api/v1/admin/queue-quotas`.

Documented semantics: an account determines the **scheduling queue and the billing owner**;
switching the current account changes subsequent job submissions, account storage access,
quota, and billing queries (`user-account.mdx`).

**Storage/files REST base is different**: file operations go to `/api/ss/...`
(proxied to the storage service — `crater/frontend/vite.config.ts`), e.g.
`GET /api/ss/files/{path}`, `GET /api/ss/rwfiles/{path}`; CLI logical roots are
`user`, `public`, `account` (`COMMANDS.md` §8).

---

## 7. Images, datasets, filesystems — who can do what

### Images (`/portal/env/images` 镜像列表, `/portal/env/registry` 镜像制作)

Documented capabilities (`imageList.mdx`, `imageCreate.mdx`, `imageSave.mdx`, `upload.mdx`):

| Capability | Available to normal users? | Detail |
|---|---|---|
| List own / public / shared images | yes | columns: 镜像与描述, 架构 (amd64/arm64), 提交者, 可见性, 创建时间 |
| Search & filter | yes | global keyword; visibility filter |
| Copy link, check validity, rename description, edit tags, set arch, change task **type** (`Jupyter|Pytorch|Ray|Custom`), delete | yes | own images only; batch delete + batch validity check supported |
| Share image to a user or an account (and revoke) | yes | `POST /api/v1/images/share`, `DELETE /api/v1/images/share` |
| **Toggle public/private visibility** | **admin only** | `POST /api/v1/admin/images/change/{id}` — doc callout: "可见性切换通常仅限管理员" |
| **Build images** | yes — 4 ways | ① Python+CUDA (Python version, CUDA version, 镜像描述, APT 软件包, Python 依赖包, 开启 Jupyter 支持, 镜像名称, 镜像标签) ② 基于现有镜像构建 (must choose a base image + description) ③ Dockerfile ④ Envd. Form can be exported/imported as JSON. Statuses: 等待中 → 构建中 → 成功/失败; tabs 构建日志 / Dockerfile / Envd 配置 |
| **Import an existing image** | yes | 导入镜像: 镜像链接 (must be a full `registry/ns/name:tag`), 镜像描述, 标签 — registers only, no build |
| **Push a local image** | yes | Get Harbor credentials (username/password, **shown once**, re-clicking resets), `docker login`, `docker tag`, `docker push` into project `user-{username}`; then import. Convention: never overwrite a non-`latest` tag |
| **Snapshot a running container** | yes | floating ball / detail button; admins may cap size and count; docs explicitly prefer Dockerfile/low-code builds over snapshots |

Endpoints: `GET /api/v1/images/available` (image picker), `GET /api/v1/images/image`,
`POST /api/v1/images/image` (import), `POST /api/v1/images/kaniko` (Pip/Apt),
`POST /api/v1/images/dockerfile`, `POST /api/v1/images/envd`, `GET /api/v1/images/kaniko`
(build list), `POST /api/v1/images/credential`, `GET /api/v1/images/quota`,
`GET /api/v1/images/cudabaseimage` (+ admin variants) — `backend/internal/handler/image/interface.go`.

### Datasets / Models (`/portal/data/datasets`, `/portal/data/models`)

* Read-only pointers into shared storage; can be created from an existing folder or
  downloaded from ModelScope / HuggingFace (`下载数据集` / `下载模型`: 来源, 仓库 ID,
  版本, optional 访问 Token). Default target `public/Datasets/<owner>/<repository>` and
  `public/Models/<owner>/<repository>`; one public copy per repo ID, reused across users.
* Create form: 名称, 描述, 文件夹位置 (+ 标签 and 开源地址 for models). Names must be unique.
* Detail tab `数据集的文件目录` / `模型的文件目录` exposes the **logical** mount path (physical
  prefix hidden) that can be pasted into a job's mount list.
* Share to user/account; download tasks can be paused/resumed/retried/deleted — deleting a
  task never deletes stored files. Only `Ready` means complete.
* Download quota: limits on concurrent (`等待中`+`下载中`) and on successful downloads in a
  rolling window; reuse of an existing public resource consumes no quota; retry/resume
  re-checks the operator's quota (`download-quota.md`).
* Admins have `admin dataset ls` and extra share routes; quota config is admin-only.
* Endpoints: `GET /api/v1/dataset/mydataset`, `GET /api/v1/dataset/detail/{id}`,
  `POST /api/v1/dataset/create`, `POST /api/v1/dataset/share/{user,queue}`,
  `GET /api/v1/model-download/models/downloads` (+`/{id}`, `/{id}/logs`).

### Shared files (`/portal/data/blocks`, label 共享文件 / **Shared Files**)

* Read-write share of personal/account files to named users or accounts;
  create with 名称 + 描述 + 文件夹; per-item actions 删除 / 个人分享 / 账户分享 / 重命名
  (creator only). Wiring public-space writes requires an admin.

### File systems

* Three spaces: 公共空间 public, 账户空间 account (only visible after joining/selecting an
  account), 用户空间 user. Upload/delete in public and account spaces needs permissions
  granted by an admin.
* Jupyter auto-mounts the user space at `/home/<user>`; batch jobs conventionally mount
  everything under `/mnt/`.
* 1 GB upload limit in the web UI; larger transfers via Jupyter/`scp` or `crater file upload`.

---

## 8. Documented REST / CLI for automation

### CLI (the officially documented automation surface)

Doc: `crater/website/content/docs/user/toolbox/cli.md`; full contract:
`crater/cli/docs/COMMANDS.md` (1043 lines, per-command options + JSON schemas).

Global: `--json` (pure JSON on stdout, implies `--no-interactive`), `--no-interactive`.
Error envelope `{category, code, message, context}`; exit codes `usage_error=2,
cancelled=3, api_error=4, system_error=5`. Pagination flags `--page`, `--page-size`
(default 15, max 200), `--all-pages`; JSON adds `pagination{page,page_size,total}`.

| Task | Command |
|---|---|
| Version / API compatibility | `crater version`, `crater compatibility [--platform URL]` → `GET /api/cli/compatibility` (public). CLI API v11, backend minimum supported CLI API v8; API v8 = approval/lock, v9 = CPU model, v10 = admin job exec, **v11 = unified DB pagination** |
| Login / identities / account | `crater auth login\|ls\|switch\|rm\|logout`, `crater account ls\|current\|use <name>` |
| Jobs list/detail | `crater job ls` (`--all`, `--user`, `--days`, `--search`, `--status`, `--type`, `--node`, `--owner`, `--from/--to`, `--interactive`, `--batch`, `--sort`, `--page*`), `crater job get\|pods\|events\|yaml\|template <name>`, `crater job logs <name> [--follow]` |
| Create interactive | `crater job create jupyter\|webide --name --image --memory [--cpu --gpu --gpu-resource --arch --env KEY=V --volume subPath:mountPath --dataset datasetID:mountPath --selector --forward name:port --template --alert --cpu-pinning]` or `--file full.json` |
| Create custom | `crater job create custom ... --working-dir /workspace --command "..." --shell sh` |
| Create distributed | `crater job create tensorflow\|pytorch --file <json>` (only `--file`) |
| Connect | `crater job exec <name> [--pod P] [-c C] [-i] [-t] [--env-mode user\|container] [-- cmd ...]` (WS `GET /api/v1/vcjobs/{name}/exec`, API v7+), `crater job ssh <name> [--connect]` |
| Misc job ops | `crater job token\|secret\|snapshot\|alert\|delete <name>` |
| Images | `crater image ls [--available]`, `crater image build ls\|get\|template\|pod`, `crater image share ...` |
| Data | `crater dataset ls\|get\|users\|queues...`, `crater template ls\|get`, `crater download create\|ls\|get\|logs\|pause\|resume\|retry\|rm` |
| Files | `crater file ls\|download\|upload\|mkdir\|mv\|rm` (logical roots `user\|public\|account`; rejects `..`, backslash, control chars) |
| Admin | `crater admin job ls\|exec\|delete\|lock\|unlock\|keep\|clean`, `admin order ...`, `admin account ...`, `admin queue-quotas`, `admin operation-logs` |

Notable `job exec` semantics: streams stdout/stderr, `--json` captures up to **16 MiB**
in `data.exec{namespace,pod,container,stdout,stderr,exit_code}`, remote non-zero exit →
exit code 4 with `context.exit_code`; run as the container's `NB_USER` with its login shell;
`--env-mode container` skips user-shell probing.

### REST API

* Swagger UI at `/swagger/index.html`, `BasePath=/api`; every handler carries
  `@Summary/@Router` annotations, so the interactive spec is the authoritative list.
* Prefixes: `/api` (public: auth, cli compatibility, dataset source logo),
  `/api/v1` (JWT), `/api/v1/admin` (JWT + platform admin role).
* Auth header: `Authorization: Bearer <accessToken>`; 401/`40101` → refresh via
  `POST /api/auth/refresh` and retry once.
* Job endpoints (all under `/api/v1/vcjobs`):
  `GET ""` (self), `GET facets`, `GET all`, `GET user/{username}`, `DELETE /{name}`,
  `GET /{name}/detail|billing|yaml|pods|template|event`, `PUT /{name}/alert`,
  `POST /{name}/ssh`, `GET /{name}/exec` (WebSocket upgrade), `POST /{name}/snapshot`,
  `POST /{name}/jupyter`→`CreateJupyterJob`, `GET /{name}/token`,
  `POST /{name}/webide`, `GET /{name}/secret`, `POST /{name}/training` (custom),
  `POST /{name}/tensorflow`, `POST /{name}/pytorch`.
  Admin mirror under `/api/v1/admin/vcjobs` (+ `/{name}/exec` for API v10+).
* Namespace-level pod diagnostics: `/api/v1/namespaces/{ns}/pods/{pod}/containers`,
  `/events`, `/containers/{ctr}/log`, `/containers/{ctr}/log/stream`, `/ingresses`,
  `/nodeports`; terminal WebSocket under `/api/v1/websocket/...`.
* Job annotations that downstream tooling can read: `crater.raids.io/task-name`,
  `task-template`, `user`, `user-id`, `alert-enabled`, `ssh-enabled`, `forwards`,
  `jupyter-token`, `webide-token`, `waiting-tolerance-seconds`,
  `ingress.crater.raids.io/<rule>`, `nodeport.crater.raids.io/<rule>`
  (`backend/internal/handler/vcjob/vcjob.go`).

### In-platform assistant (limited)

`crater-agent.mdx`: can query only the current user's jobs in the current account, node/cluster
capacity, and diagnose jobs; it can propose **page navigation and form pre-fill** (applied with
"应用到表单") but **cannot read raw logs and cannot create/stop/delete jobs**; it cannot open or
fill the image-build forms (Pip/Apt, Dockerfile, Envd). Personal LLM config uses an
OpenAI-compatible HTTPS endpoint with an API key that is encrypted at rest.

---

## 9. Admin-only / unsupported for normal users

| Item | Status |
|---|---|
| Public/private toggle on an image, admin image list, CUDA base-image management | **admin only** (`/api/v1/admin/images/*`) |
| Queue quotas, per-user storage quota, storage capability inspection | **admin only** (`/api/v1/admin/queue-quotas`, `/api/v1/admin/storage/*`) |
| Cross-user job listing / job detail / exec / delete, lock/unlock/keep, cleanup jobs | **admin only** (`/api/v1/admin/vcjobs/*`, `crater admin ...`) |
| Operation logs, cronjob policy, whitelist, GPU-abuse analysis config, platform LLM config, scheduler extender config | **admin only** (`/api/v1/admin/system-config/*`, `/api/v1/admin/operations/*`) |
| Approval-order review (approve/reject) | **admin only**; users may only `order submit\|edit\|cancel` |
| Restart a job in place | **not supported** — clone + resubmit |
| Retry policy / retry count on custom jobs | **not exposed** |
| Choosing a queue in the job form | **not supported** — switch account instead |
| Self-registration | only if an admin enables `允许自主注册` |
| Legacy ACT API token login | **removed** |
| Public/account-space writes, creating a share of public files, larger-than-1 GB web upload | requires **admin action** or a workaround (Jupyter/scp/CLI) |
| `SYS_ADMIN` in the job container | off by default; needs a per-user admin grant, otherwise 403 |
| GPU job runtime | reclaimed at 4 days without an admin lock; low-utilization jobs are reclaimed after ~2.5 h idle |
| Jupyter queue wait | auto-cancelled after 5 minutes with no resources |

---

## 10. Things an automation engineer will trip over

1. `DELETE /api/v1/vcjobs/{name}` is a single endpoint behind *cancel*, *stop* and *delete* —
   the legal transition depends on the current phase (`Deleted` vs metadata-only rows).
2. Job names are display names: **duplicates allowed**, ≤40 chars. All real API paths use the
   **platform job name** (`data.jobName` in detail, `jobName` param in CLI), not the display
   name; CLI calls this "平台作业名".
3. The current account (queue) is implicit state carried by the JWT. Always
   `GET /api/auth/check` or `crater account current` before submitting, and switch explicitly.
4. `volumeMounts[].type` is `1` = filesystem subPath (relative to `user`/`public`/`account`
   space) and `2` = dataset (`datasetID` must be > 0) — the same numeric contract the CLI
   encodes via `--volume` and `--dataset`.
5. Storage quota is checked **only when mounts exist**; a quota query error blocks submission,
   so an automation that mounts nothing can bypass quota-related flakiness (documented, not a bug).
6. Some UI columns (billing/points, GPU-abuse profile status, approval orders) appear only when
   the corresponding feature is enabled; do not hard-code their presence in scrapers.
7. Docs are occasionally ahead of/behind the code: the exported-template `version` in
   `interactive.md` (`20260922`) is not the current metadata version (`20261030`), and the
   docs describe the image-list visibility toggle as admin-only although the endpoint exists in
   both trees. Prefer `/swagger` + `crater compatibility` for version-sensitive automation.
