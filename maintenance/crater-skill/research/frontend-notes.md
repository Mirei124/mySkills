# Crater Web UI — Navigation & Form Structure (browser-automation notes)

Source: local checkout `<repo>/crater`, commit `6d06c0ba`
(2026-12-01, `feat(agent): migrate tools and form assistance (#585)`).
Frontend root: `crater/frontend` (React 19 + TypeScript, Vite, TanStack Router file-based routes,
react-hook-form + zod, TanStack Query, ky, jotai, shadcn/radix UI, i18next).

Method: static reading of source only. No build, no dev server, no repo modification.
All API paths below are the **browser-visible** paths (ky `prefixUrl = ${apiBase}/api`, `apiBase`
defaults to `''`, so most calls are `/api/v1/...`; see `src/services/client.ts:36` and
`src/utils/store/config.ts:27-55`).

---

## 0. Five facts that matter most

| # | Fact | Value |
|---|------|-------|
| 1 | Login token storage | `localStorage["crater-auth-session"]` = `{"accessToken":"…","refreshToken":"…","generation":"…"}`. Legacy single keys `access_token` / `refresh_token` still exist as constants but are **removed on every save** (`src/services/auth-session.ts:17,67-74`, `src/utils/store/index.ts:36-37`). Request header: `Authorization: Bearer <accessToken>` (`src/services/session-client.ts:149`). |
| 2 | Create-job routes | `/portal/jobs/new/jupyter-job`, `/portal/jobs/new/webide-job`, `/portal/jobs/new/single-job` (custom), `/portal/jobs/new/pytorch-ddp-job`, `/portal/jobs/new/tensorflow-ps-job` (+ unlinked `emias-job`, `emias-jupyter-job`, `seacs-job`) |
| 3 | Create submit API | `POST /api/v1/vcjobs/jupyter` \| `/webide` \| `/training` \| `/pytorch` \| `/tensorflow` (`src/services/api/vcjob.ts:568-584`). Job-list prefix is **scheduler-dependent**: `vcjobs` (volcano, default) \| `aijobs` (colocate) \| `spjobs` (sparse) — `src/utils/store/index.ts:129-141`. |
| 4 | Stop / delete / cancel | All three are the **same endpoint**: `DELETE /api/v1/vcjobs/{jobName}` (`apiJobDelete`). Admin view uses `DELETE /api/v1/admin/vcjobs/{jobName}`. No restart endpoint exists. |
| 5 | Form labels are mostly **hard-coded Chinese** | Only resource/image/env/mount/forward/other-options/tensorboard fields use i18n keys. `作业名称`, `启动命令`, `工作目录`, `基本设置`, page titles etc. are Chinese string literals → text selectors must match Chinese, not `t()` keys. |

---

## 1. App shell and authentication plumbing

| Concern | Detail | File |
|---|---|---|
| Root redirect | `/` → `/portal` (`redirect({to:'/portal'})`) | `src/routes/index.tsx:3-8` |
| Portal guard | `beforeLoad` redirects unauthenticated users to `/auth?redirect=<current href>&token=` | `src/routes/portal/route.tsx:38-49` |
| API base | `/api` (+ optional `url.apiBase` from `localStorage["app_config"]`, loaded from `/config.json`) | `src/services/client.ts:36`, `src/utils/store/config.ts:53` |
| Auth header | `Authorization: Bearer <accessToken>`; auto-refresh on 401 + code 40102 via `POST /api/auth/refresh` | `src/services/session-client.ts:86-141,149` |
| Invalid session | clears session, sets `sessionStorage["auth-session-hint"]`, hard-navigates to `/auth` | `src/services/client.ts:210-215` |
| Session bootstrap | `restoreAuthSession()` (legacy refresh exchange) then `GET /api/auth/check` | `src/hooks/use-auth.tsx:59-102`, `src/services/api/auth.ts:142-168` |
| Sidebar | group/item labels from `navigation.*` i18n keys | `src/routes/portal/route.tsx:68-196` |
| Account (queue) switcher | `POST /api/v1/auth/switch {queue}` → replaces tokens | `src/services/api/auth.ts:172-199`, `src/components/sidebar/team-switcher.tsx:81` |

`globalSettings` (jotai `atomWithStorage`, key `settings`) holds `{scheduler: 'volcano'|'colocate'|'sparse', hideUsername}`
(`src/utils/store/index.ts:104-114`); this determines the job URL segment. Overwriting that key to `{"scheduler":"volcano","hideUsername":false}`
pins the automation to `vcjobs`.

---

## 2. Route table

### 2.1 Auth & entry

| URL | Component file | Key labels (zh / en) | API called |
|---|---|---|---|
| `/auth` | `src/routes/auth/index.tsx`; form `src/routes/auth/-components/login-form.tsx` | 用户登录 / (hard-coded zh only) · 账号 · 密码 · 登录 | `GET /api/auth/mode` (loader, `src/services/query/auth.ts`), `POST /api/auth/login`, `GET /api/auth/check` |
| `/auth?redirect=<path>&token=<jwt>` | same | — | auto-login with `token` on mount (`login-form.tsx:172-179`) |
| `/` | `src/routes/index.tsx` | — | none (redirect) |

### 2.2 Portal (user) pages

| URL | Component file | Key labels (zh / en) | Primary API |
|---|---|---|---|
| `/portal/overview` | `src/routes/portal/overview/index.tsx` | 平台概览 / Platform Overview | `GET /api/v1/vcjobs/all`, `GET /api/v1/vcjobs/all/facets`, `GET /api/v1/context/billing/summary`, `GET /api/v1/system-config/billing` |
| `/portal/jobs/inter` | `src/routes/portal/jobs/inter/index.tsx` | 交互式作业 / Interactive Jobs | `GET /api/v1/vcjobs?job_type=jupyter&job_type=webide…`, `GET /api/v1/vcjobs/facets` |
| `/portal/jobs/custom` | `src/routes/portal/jobs/custom/index.tsx` → `src/components/job/overview/custom-jobs.tsx` | 自定义作业 / Custom Jobs | `GET /api/v1/vcjobs` (job_type = all non-interactive), `…/facets` |
| `/portal/jobs/detail/$name?tab=<tab>` | `src/routes/portal/jobs/detail/$name.tsx` + `src/components/job/detail/index.tsx` | 作业详情 (title = job `name`) | see §5 |
| `/portal/jobs/new/<type>` | `src/routes/portal/jobs/new/*.tsx` | see §4.1 | see §4.1 |
| `/portal/jobs/tensorboard` | `src/routes/portal/jobs/tensorboard/index.tsx` | TensorBoard | tensorboard APIs (`src/services/api/tensorboard.ts`) |
| `/portal/jobs/new/tensorboard?sourceJob=<job>` | `src/routes/portal/jobs/new/tensorboard.tsx` | — | create TensorBoard panel from a job |
| `/portal/templates` | `src/routes/portal/templates/index.tsx` | 作业模板 / Job Templates | `GET /api/v1/jobtemplate/list`, `POST /api/v1/jobtemplate/create` |
| `/portal/env/images` | `src/routes/portal/env/images/index.tsx` | 镜像列表 / Image List | `GET /api/v1/images/image`(paged), delete/share per `src/services/api/imagepack.ts` |
| `/portal/env/registry` | `src/routes/portal/env/registry/index.tsx` | 镜像创建 / Image Creation | `GET /api/v1/images/kaniko`, `POST /api/v1/images/kaniko` |
| `/portal/env/registry/$name` | `src/routes/portal/env/registry/$name.tsx` | — | `GET /api/v1/images/getbyname?name=…` |
| `/portal/data/datasets` | `src/routes/portal/data/datasets/index.tsx` → `src/components/file/data-view.tsx` | 数据集 / Datasets | `GET /api/v1/dataset/mydataset` |
| `/portal/data/datasets/$id` | `src/routes/portal/data/datasets/$id.tsx` | — | `GET /api/v1/dataset/detail/{id}` |
| `/portal/data/models` | `src/routes/portal/data/models/index.tsx` | 模型 / Models | `src/services/api/modeldownload.ts` |
| `/portal/data/blocks` | `src/routes/portal/data/blocks/index.tsx` | 共享文件 / Shared Files | dataset/file APIs |
| `/portal/files/$` (splat = path) | `src/routes/portal/files/$.tsx` → `src/components/file/file-system-table.tsx` | 文件系统 / File System | `GET /api/ss/files/{path}`, `MKCOL /api/ss/{path}`, `DELETE /api/ss/delete/{path}`, `GET /api/v1/storage/my-quota`, `GET /api/v1/storage/capabilities` |
| `/portal/account/member` | `src/routes/portal/account/member.tsx` | 成员管理 / Member | account member APIs (`src/services/api/account.ts`) |
| `/portal/account/statistics` | `src/routes/portal/account/statistics.tsx` | 卡时统计 / Usage Statistics | `GET /api/v1/accounts/by-name/{queue}` + `GET /api/v1/statistics`, `…/statistics/rankings` |
| `/portal/users/$name` | `src/routes/portal/users/$name.tsx` | 个人主页 / Personal Page | `GET /api/v1/vcjobs/user/{username}`, user profile |
| `/portal/monitor/gpu` \| `/idle` \| `/network` | `src/routes/portal/monitor/*.tsx` | 加速卡监控 / GPU · 空闲资源 / Free Resources · 网络监控 / Network | Grafana iframes + node APIs |
| `/portal/more/user` | `src/routes/portal/more/user.tsx` | 用户设置 / User Settings | `PUT /api/v1/context/attributes`, email code endpoints |
| `/portal/more/orders` | `src/routes/portal/more/orders/index.tsx` | 我的工单 / My Orders | `src/services/api/approvalorder.ts` |
| `/portal/more/version` | `src/routes/portal/more/version.tsx` | 关于 / Version Information | backend version from auth check |
| `/ingress/jupyter/$name` | `src/routes/ingress/jupyter.$name.tsx` | Jupyter Lab | proxied Jupyter (iframe), `GET /api/v1/vcjobs/{name}/token` |
| `/ingress/webide/$name` | `src/routes/ingress/webide.$name.tsx` | Code Server | proxied code-server, `GET /api/v1/vcjobs/{name}/secret` |

Admin mirror (`src/routes/admin/**`): `/admin/overview`, `/admin/jobs`, `/admin/jobs/$name`,
`/admin/users`, `/admin/accounts`, `/admin/cluster/nodes`, `/admin/cluster/resources`,
`/admin/env/images`, `/admin/env/registry`, `/admin/data`, `/admin/files/$`, `/admin/storage`,
`/admin/statistics`, `/admin/gpu-analysis`, `/admin/cronjobs`, `/admin/operation-logs`,
`/admin/monitor/{gpu,idle,network}`, `/admin/more/{version,orders}`.

Sidebar groups (`src/routes/portal/route.tsx:72-195`):
资源与监控 / 作业与服务 / 数据与镜像 / 其他, with sub-items 我的作业 → {自定义作业, 交互式作业},
镜像管理 → {镜像创建, 镜像列表}, 数据管理 → {数据集, 模型, 共享文件}, 更多 → {用户设置, 我的工单, 关于}.

---

## 3. Login page

### 3.1 Fields

| Field (UI label zh) | RHF name | Control | Default | Validation | Source |
|---|---|---|---|---|---|
| 账号 | `username` | `<Input>` text, `autoComplete="username"`, lowercased on input | `''` | `z.string().trim().toLowerCase()` then `usernameSchema`: non-empty (用户名不能为空), ≤20 (用户名最多 20 个字符), regex `^[a-z][a-z0-9-]*[a-z0-9]$` (只能包含小写字母和数字，中划线可作为连接符) | `login-form.tsx:185-223`, `login-schema.ts:20-27`, `src/services/auth-username.ts:6-10` |
| 密码 | `password` | `<Input type="password">`, `autoComplete="current-password"` | `''` | non-empty (密码不能为空) | `login-form.tsx:224-246` |
| 我已阅读并同意《隐私政策》 | `acceptPrivacy` | `<Checkbox id="acceptPrivacy">` | `localStorage["privacy_accepted"]` (false if unset) | must be `true` (请先阅读并同意隐私政策方可登录) | `login-form.tsx:249-273` |
| 登录 / 统一身份登录 | — | submit `LoadableButton` (loading text 登录中) | — | blocks while `status==='pending'` | `login-form.tsx:281-292` |

Mode tabs (when `enableLdap && enableNormalLogin`): `统一身份登录` (`ldapAlias`) vs `普通登录`
(`src/routes/auth/index.tsx:248-267`). Default mode = LDAP if enabled, else normal.
Other links: 忘记密码？(toast 请联系管理员重置密码), 立即注册 / 还没有账号？.

### 3.2 Submit flow

1. `POST /api/auth/login` body `{ auth: 'normal' | 'ldap', username, password }`
   (`src/services/api/auth.ts:124-129`; body built in `login-form.tsx:160-170`).
   Response `{data:{accessToken, refreshToken, user, context}}`.
2. `replaceAuthSession()` writes `localStorage["crater-auth-session"]` (removes `access_token`/`refresh_token`)
   (`src/services/auth-session.ts:67-74,141-158`; `src/hooks/use-auth.tsx:109-114`).
3. `GET /api/auth/check` → `{user, context, version}` → jotai atoms `atomUserInfo`, `atomUserContext`
   (`src/hooks/use-auth.tsx:117-128`).
4. Success toast `你好，用户<nickname>` then `navigate({to: redirect || '/portal', replace:true})`
   (`login-form.tsx:124-127`).
5. Error mapping: 40106 invalid credentials → field error on `password`; 40105/legacy LDAP-not-found → `username`;
   40103 must-register → root error (`login-form.tsx:129-157`).

### 3.3 Storage keys touched by auth

| Key | Store | Content |
|---|---|---|
| `crater-auth-session` | localStorage | `{"accessToken","refreshToken","generation"}` — **the token store** |
| `access_token`, `refresh_token` | localStorage | legacy only; deleted on every `saveSession` |
| `privacy_accepted` | localStorage | `true` once the privacy checkbox was ticked |
| `auth-session-hint` | sessionStorage | one-shot error message shown on `/auth` |
| `i18nextLng` | localStorage (+sessionStorage+cookie) | language chosen in user menu |
| `app_config`, `app_config_version` | localStorage | runtime config incl. `url.apiBase`, Grafana URLs |
| `settings`, `last_view`, `github-star-card-dismissed` | localStorage | scheduler choice, last view, star card |

Logout (`src/hooks/use-auth.tsx:141-151`): clear session → `setLastView('portal')` → clear atoms/query cache.
UI entry: user menu → 退出登录 / Logout (`src/components/sidebar/nav-user.tsx:191-201`).

---

## 4. Job creation

### 4.1 Entry points and pages

`src/components/job/new-job-button.tsx:25-59` defines the split "新建" button:

| Job kind | URL | Component | Submit API | After success |
|---|---|---|---|---|
| Jupyter Lab (interactive) | `/portal/jobs/new/jupyter-job` | `src/routes/portal/jobs/new/jupyter-job.tsx` | `POST /api/v1/vcjobs/jupyter` | toast `作业 <name> 创建成功` → `/portal/jobs/inter` |
| Web IDE (interactive) | `/portal/jobs/new/webide-job` | `src/routes/portal/jobs/new/webide-job.tsx` | `POST /api/v1/vcjobs/webide` | → `/portal/jobs/inter` |
| 自定义作业 / Custom job | `/portal/jobs/new/single-job` | `src/routes/portal/jobs/new/single-job.tsx` | `POST /api/v1/vcjobs/training` | → `/portal/jobs/custom` |
| PyTorch DDP | `/portal/jobs/new/pytorch-ddp-job` | `src/routes/portal/jobs/new/pytorch-ddp-job.tsx` | `POST /api/v1/vcjobs/pytorch` | → `/portal/jobs/custom` |
| TensorFlow PS | `/portal/jobs/new/tensorflow-ps-job` | `src/routes/portal/jobs/new/tensorflow-ps-job.tsx` | `POST /api/v1/vcjobs/tensorflow` | → `/portal/jobs/custom` |
| 单机训练作业 (EMIAS, no menu entry) | `/portal/jobs/new/emias-job` | `emias-job.tsx` | `POST …/training` | — |
| 协同 Jupyter (EMIAS, no menu entry) | `/portal/jobs/new/emias-jupyter-job` | `emias-jupyter-job.tsx` | `POST …/jupyter` | — |
| Sparse/SEACS (no menu entry) | `/portal/jobs/new/seacs-job` | `seacs-job.tsx` | `POST …/training` (`apiSparseCreate`, extends the training payload) | — |

Search params on all of them (`publishValidateSearch`, `src/components/job/publish.tsx:51-61`):
`?fromJob=<jobName>` (clone from an existing job) and `?fromTemplate=<id>` (load a saved template).
`new-job-button.tsx` always passes `{fromJob:'', fromTemplate:0}`.

Interactive list "新建" = [Jupyter, Web IDE]; custom list "新建" = [PyTorch DDP, TensorFlow PS, Custom]
(`new-job-button.tsx:55-59`).

### 4.2 Page layout (single-job and Jupyter identical structure)

Three-column form (`lg:grid-cols-3`):

- **Left/main card 基本设置 / Basic settings**: 作业名称, resource trio (CPU/内存/GPU), 加速卡型号,
  RDMA switch, vGPU block, 容器镜像, [Shell / 启动命令 / 工作目录] (custom only), TensorBoard 事件目录.
- **Right column accordions** (all `AccordionCard`):
  `数据挂载 / Data Mounting` (`VolumeMountsCard`), `外部访问 / External Access` (`ForwardFormCard`),
  `环境变量 / Add 环境变量` (`EnvFormCard`, collapsed by default), `其他选项 / Other Options`
  (`OtherOptionsFormCard`, open by default).
- **Bottom of main column**: `TemplateInfo` — job instructions markdown, or the loaded
  template/job header (`作业模板 / 预设模板`, `从作业 X 加载模板配置`).
- **Header toolbar**: `AI 帮我选择/辅助填写` agent button, 导入 (FormImportButton), 导出 (FormExportButton),
  发布模板 (PublishConfigForm, title 创建模板/更新模板), 提交作业 (JobSubmitButton).

### 4.3 Field table — 自定义作业 (`single-job.tsx`)

i18n key column is empty when the label is a hard-coded Chinese literal.

| Field label (zh) | en (i18n value, where it exists) | i18n key | RHF path | Control | Default | Validation / notes |
|---|---|---|---|---|---|---|
| 作业名称 | — | — | `jobName` | text Input (autofocus on Jupyter) | `''` | 1–40 chars (作业名称不能为空 / 作业名称最多包含 40 个字符); 名称可重复 |
| CPU (核数) | CPU (Number of Cores) | `resourceForm.cpuLabel` | `task.resource.cpu` | number Input, integer keys blocked (`- + e E .`) | `1` | int ≥ 0 (CPU 核数不能小于 0) |
| 内存 (GiB) | Memory (GiB) | `resourceForm.memoryLabel` | `task.resource.memory` | number Input | `2` | int ≥ 0 (内存大小不能小于 0) |
| GPU (卡数) | GPU (Card Count) | `resourceForm.gpuCountLabel` | `task.resource.gpu.count` | number Input | `0` | int ≥ 0 (指定的 GPU 卡数不能小于 0) |
| GPU 型号 | GPU Model | `resourceForm.gpuModelLabel` | `task.resource.gpu.model` | Combobox (searchable) | unset | required when count > 0 (加速卡型号不能为空); hidden while count = 0 |
| 启用 RDMA | Enable RDMA | `resourceForm.rdmaLabel` | `task.resource.network.enabled` | Switch | `false` | shown only when the selected GPU has networks; picking a network sets `task.resource.network.model` (RDMA 型号不能为空) |
| vGPU | vGPU | — (hard-coded) | `task.resource.vgpu.enabled` / `.models[]` | Switch + repeatable {vGPU 类型 (Combobox), 数量 (number)} rows + 添加配置 | `false`, no models | label min 1 (vGPU 模型名称不能为空), count ≥ 0 (vGPU 数量不能小于 0); shown only if the GPU has vGPU resources |
| 空闲资源查询 | Free Resource Query | `resourceForm.freeResourceButton` | — | button opening a Grafana sheet | — | read-only |
| 容器镜像 | Container Image | `imageFormField.label` | `task.image` `{imageLink, archs[]}` | Combobox with 标签 (tag) and 架构 (arch) filters | `{imageLink:'', archs:[]}` | imageLink non-empty (容器镜像不能为空) |
| Shell | Shell | — (hard-coded, values are literals) | `task.shell` | Select: `/crater-start.sh` (普通用户), `bash` (ROOT 用户), `sh` (ROOT 用户) | `/crater-start.sh` (custom) / `''` (Jupyter, Web IDE) | required marker; free of zod constraint |
| 启动命令 | — | — | `task.command` | Textarea (font-mono, 30 lines) | `''` | optional; split statements with `;`; empty ⇒ image entrypoint |
| 工作目录 | — | — | `task.workingDir` | Input (font-mono) | `/home/<username>` | required marker only; defaults to home, persisted |
| TensorBoard 事件目录（可选） | TensorBoard event directory (optional) | `tensorboard.jobForm.logDirLabel` | `tensorboardLogDir` | Input + default-path description | `''` → platform default `getDefaultTensorboardLogDir('/home/<user>')` | `''` or absolute path (tensorboard.singleJob.absolutePath) |
| 数据挂载 (card) | Data Mounting | `volumeMounts.cardTitle` | `volumeMounts[]` | per row: Tabs 文件/数据 (FireSelectDialog / DatasetMountSelect), 挂载点 Input | `[{type:1, subPath:'user', mountPath:'/home/<user>'}]` | subPath non-empty (挂载源不能为空); mountPath: non-empty, starts with `/`, no `..`, no `//`, not `/` |
| 外部访问 (card) | External Access | `forwardCard.title` | `forwards[]` | rows: 规则名 + 端口号; 添加端口转发规则 | `[]` | name 1–20, `/^[a-z]+$/` (只能包含小写字母); port positive int |
| 环境变量 (card) | Add 环境变量 (button) | `envFormCard.addButton` | `envs[]` | rows: 变量名 / 变量值 (font-mono) | `[]` | both non-empty (环境变量名不能为空 / 环境变量值不能为空) |
| 其他选项 (card) | Other Options | `otherOptionsFormCard.accordionTitle` | — | accordion | open | — |
| 为本次作业启用 SYS_ADMIN | Enable SYS_ADMIN for this job | `jobs.new.enableSysAdmin` | `sysAdminEnabled` | Switch | `false` | admin-controlled visibility |
| 接收状态通知 | Receive status notifications | `otherOptionsFormCard.receiveStatusNotifications` | `alertEnabled` | Switch | `true` | — |
| 开启CPU绑核 | Enable CPU Pinning | `otherOptionsFormCard.enableCpuPinning` | `cpuPinningEnabled` | Switch + confirm dialog (Confirm CPU Pinning / 取消 / 确认) | `false` | dialog text warns resources can no longer be auto-adjusted |
| 目标节点控制 | Target Node Control | `otherOptionsFormCard.targetNodeControl` | `nodeSelector.enable` | Switch | `false` | when enabled, nodes list must be non-empty (请选择工作节点) |
| 白名单 / 黑名单 | Allow List / Block List | `otherOptionsFormCard.mode.include/exclude` | `nodeSelector.mode` | Tabs `include` \| `exclude` | `include` | sends k8s `kubernetes.io/hostname` `In`/`NotIn` selector |

Extra client-side check on Jupyter submit only (`jupyter-job.tsx:341-359`): if `gpu.count > 0 && cpu <= 2 &&
memory <= 4` the form is blocked with 请增加 CPU 核数 / 请增加内存大小 and a hint about OOM kills — **automation must set
cpu ≥ 3 or memory ≥ 5 whenever a GPU is requested**.

### 4.4 Resource → k8s mapping

`convertToResourceList` (`src/utils/form.ts:366-383`):

```
{ cpu: "<cpu>", memory: "<memory>Gi" }
if gpu.count>0 && gpu.model:  [network.model]="1" (if RDMA), vgpu models label=count, [gpu.model]="<count>"
```

Dropdown data sources:

| Dropdown | Endpoint | Shape used |
|---|---|---|
| GPU/accelerator models | `GET /api/v1/resources?withVendorDomain=true` (`src/services/api/resource.ts:57-63`) | filter `amountSingleMax > 0`, sorted desc; `{value:name, label, detail}` |
| RDMA networks for selected GPU | `GET /api/v1/resources/{gpuID}/networks` (`resource.ts:66-69`) | `amountSingleMax > 0` |
| vGPU models for selected GPU | `GET /api/v1/resources/{gpuID}/vgpu` (`resource.ts:144-147`) | `vgpuResource` present |
| Container images | `GET /api/v1/images/available?type=jupyter\|webide\|custom\|pytorch\|tensorflow` (`src/services/api/vcjob.ts:625-626` via `src/services/query/image.ts:57-92`) | dedupe by `imageLink`, drop entries without description/userInfo, newest first |
| Node names (node selector) | node list API (`useNodeNames`) | plain names |
| Datasets for mounting | `GET /api/v1/dataset/mydataset` (`src/components/form/dataset-mount-select.tsx:29`) | `{id,name,type}` |
| Files for mounting | `GET /api/ss/files/{path}` (`src/components/file/file-select-dialog.tsx`) | `user`, `account`, `public` roots map to `/home/<user>`, `/data/account`, `/data/public` |

### 4.5 Submit payload (single-job)

Built in `single-job.tsx:258-279`; type `ITrainingCreate` (`src/services/api/vcjob.ts:514-533`):

```json
{
  "name": "<jobName>",
  "sysAdminEnabled": false,
  "resource": {"cpu":"4","memory":"8Gi","NVIDIA-A100":"1"},
  "image": {"imageLink":"registry/...:tag","archs":["linux/amd64"]},
  "shell": "/crater-start.sh",
  "command": "python train.py",
  "workingDir": "/home/alice",
  "volumeMounts": [{"type":1,"subPath":"user","mountPath":"/home/alice"}],
  "envs": [{"name":"FOO","value":"bar"},{"name":"TENSORBOARD_LOGDIR","value":"/home/alice/tb/..."}],
  "forwards": [{"name":"http","port":8080}],
  "alertEnabled": true,
  "cpuPinningEnabled": false,
  "selectors": [{"key":"kubernetes.io/hostname","operator":"In","values":["node-1"]}],
  "template": "{\"version\":\"...\",\"type\":\"...\",\"data\":{...}}"
}
```

- `TENSORBOARD_LOGDIR` is appended to envs by `withTensorboardLogDirEnv` (`src/utils/tensorboard.ts`).
- `template` is the whole form serialized (`exportToJsonString(MetadataFormCustom|MetadataFormJupyter, values)`).
- Jupyter/Web IDE payload is `IJupyterCreate` — same minus `shell/command/workingDir` (`jupyter-job.tsx:254-266`).
- PyTorch/TensorFlow payload is `ITensorflowCreate` with `tasks[]` (`ps`/`master` + `worker`) instead of a single task.

Error handling on submit: `useJobCreateBillingBlockDialog` opens the billing block dialog when
`code === LEGACY_ERROR_BUSINESS_LOGIC_ERROR` and `msg` starts with `billing precheck blocked:`; code 40303 (user banned)
shows 禁止提交作业 toast; otherwise the global error toast (`src/hooks/use-job-create-billing-block.ts:14-37`).

### 4.6 Templates and presets

| Feature | Mechanism | API |
|---|---|---|
| Clone from job (`fromJob`) | `FormImport`-style: `apiJobTemplate(jobName)` returns the serialized form JSON, imported, then `form.reset()`; toast 已加载作业 X 的模板配置 | `GET /api/v1/vcjobs/{jobName}/template` (`src/hooks/use-template-loader.ts:98-134`) |
| Preset template (`fromTemplate=<id>`) | `getJobTemplate(id)`, replaces `/home/${CRATER_USERNAME}` with the real home, resets form, shows template name/describe/author + markdown | `GET /api/v1/jobtemplate/{id}` (`use-template-loader.ts:136-187`) |
| Template list page | `/portal/templates` list + create/update/delete dialogs | `GET /api/v1/jobtemplate/list`, `POST /api/v1/jobtemplate/create`, `PUT /api/v1/jobtemplate/update/{id}`, `DELETE /api/v1/jobtemplate/delete/{id}` |
| Publish current form as template | dialog 创建模板/更新模板 (fields name/description/document) | `POST /api/v1/jobtemplate/create` (`src/components/job/publish.tsx:118-183`) |
| Import/Export file | JSON `{version,type,data}` upload/download; version migration chain | client-side only (`src/utils/form.ts:248-334`) |

Clone entry: job list "克隆" menu item and detail-page 克隆作业 button both navigate to
`/portal/jobs/new/<type-for-that-job>?fromJob=<jobName>` (`new-job-button.tsx:61-76`,
`job-actions-menu.tsx:146-151`, `detail/index.tsx:477-493`).

---

## 5. Job detail page

URL `/portal/jobs/detail/<jobName>?tab=<key>` (`src/routes/portal/jobs/detail/$name.tsx`,
`detailValidateSearch` in `src/components/layout/detail-page.tsx:63-74`). Tab state lives **only in the query
string** — `?tab=base` etc. Deep-linking works; missing/empty tab selects the first visible tab.

### 5.1 Tabs

| `?tab=` key | Label (zh) | en i18n | Content | API / source | Visible when |
|---|---|---|---|---|---|
| `profile` | 统计信息 | — (hard-coded) | `<ProfileDashboard data={data}>` — CPU/GPU/memory gauges + schedule info | uses `detail.profileData` (from detail API); further per-metric queries in `src/components/metrics/*` | hidden when no `profileData`, or status Running / NotStarted |
| `base` | 基本信息 | — | `<PodTable>` — Pod 名称/状态/内网 IP/节点/申请资源 + per-pod actions (网页终端, 外部访问, 资源监控, 容器日志) | `GET /api/v1/vcjobs/{name}/pods`; per-pod: `GET /api/v1/namespaces/{ns}/pods/{pod}/containers`, `…/containers/{c}/log`, `…/ingresses` | hidden when MetadataOnly or completed > 3 days ago |
| `config` | 作业配置 | — | YAML viewer (`LazyContent type="yaml"`) + 克隆作业 icon button | `GET /api/v1/vcjobs/{name}/yaml` | always |
| `event` | 作业事件 (历史事件 when terminated) | — | `<EventTimeline>` | `GET /api/v1/vcjobs/{name}/event`, falls back to `detail.events` | always |
| `order` | 相关工单 | — | `<JobOrderList>` | `listJobApprovalOrders(jobName)` | only if ≥1 order exists |
| `monitor` | 基础监控 | — | Grafana iframe: `${grafana.job.basic}?var-job=<job>&from=<startedAt>&to=<completedAt\|now>` | **no JSON API** (iframe) | hidden when NotStarted |
| `gpu` | 加速卡监控 | — | Grafana iframe: `${grafana.job.nvidia}?var-job=…` | **no JSON API** (iframe) | hidden unless resources contain an NVIDIA GPU, and not NotStarted |

Also on the page (header + info strip):

| Element | zh label | API |
|---|---|---|
| Info strip | 账户 (queue) · 用户 · 状态 · 累计消耗 · 创建于 · 开始于 · 完成于 | `GET /api/v1/vcjobs/{name}/detail`; `GET /api/v1/vcjobs/{name}/billing`; `GET /api/v1/approvalorder/name/{jobName}?type=job` (orders) |
| Pod ingress prefixes | `PrefixLinkButton` (external access prefixes) | `GET /api/v1/namespaces/{ns}/pods/{pod}/ingresses` |
| SSH | SSH 端口 dialog | `POST /api/v1/vcjobs/{name}/ssh` |
| 保存镜像 | 保存镜像 → dialog 保存镜像/取消/保存 | `POST /api/v1/vcjobs/{name}/snapshot`, then navigate `/portal/env/registry` |
| Jupyter Lab / Code Server | buttons | `/ingress/jupyter/$name`, `/ingress/webide/$name` |
| AI 辅助 | `Crater-Agent` button (diagnose-job) | agent APIs |

There is **no dedicated "logs" tab**. Logs are reached from `基本信息` → pod row → 容器日志 (LogDialog) or the
single-pod card → 容器日志. Log data: `GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{container}/log?timestamps=&follow=false&previous=false&tailLines=500`
(Base64 body decoded client-side, `src/components/codeblock/log-dialog.tsx:104-121`); live tail:
`GET /api/v1/namespaces/{ns}/pods/{pod}/containers/{c}/log/stream` (chunked, `log-dialog.tsx:210-223`).
Terminal: WebSocket `wss://<host>/api/v1/websocket/namespaces/{ns}/pods/{pod}/containers/{c}/terminal?token=<accessToken>`
(`src/services/terminal-session.ts:16-31`).

---

## 6. Action buttons

### 6.1 Job list row menu (`JobActionsMenu`, `src/components/job/overview/job-actions-menu.tsx`)

| Action | Label zh / en (i18n key) | Shown when | Confirmation | API |
|---|---|---|---|---|
| 详情 / Details | `jobs.actions.dropdown.details` | always | — | navigate `/portal/jobs/detail/<jobName>?tab=` |
| 克隆 / Clone | `jobs.actions.dropdown.clone` | non-admin | — | navigate `/portal/jobs/new/<type>?fromJob=<jobName>` |
| 训练面板 / Training panel | `tensorboard.jobAction.createPanel` | non-admin | — | navigate `/portal/jobs/new/tensorboard?sourceJob=<jobName>` |
| 申请作业锁定 / Lock (request) | `JobLockMenuItem` (hard-coded 申请作业锁定) | non-admin, Running | sheet with 申请原因 textarea | `POST` approval order (`src/services/api/approvalorder.ts`) |
| 取消作业 / Cancel | `jobs.actions.dropdown.cancel` | NotStarted | AlertDialog 取消作业 · "作业 {name} 将取消，是否放弃排队？" · buttons 取消 / 确认 | `DELETE /api/v1/vcjobs/{jobName}` |
| 停止 / Stop | `jobs.actions.dropdown.stop` | Running | AlertDialog 停止作业 · "作业 {name} 将停止，请确认已经保存好所需数据。" · buttons 取消 / 停止 | same `DELETE` |
| 删除 / Delete | `jobs.actions.dropdown.delete` | terminated / other | AlertDialog 删除作业 · "作业 {name} 将删除，所有数据将被清理。" · buttons 取消 / 删除 | same `DELETE` |
| 锁定 / 解锁 / 延长 (admin) | `adminJobOverview.actions.dropdown.lock/unlock/extend` | admin | DurationDialog | `PUT /api/v1/admin/operations/add/locktime`, `PUT …/clear/locktime` |

Menu trigger is an icon-only ghost button (`sr-only` label = `jobs.actions.dropdown.ariaLabel`, zh 操作 / en Actions).

Bulk: `RemoteDataTable.multipleHandlers` → title `jobs.handlers.stopOrDeleteTitle` ("停止或删除 N 个作业"),
description `jobs.handlers.stopOrDeleteDescription`, then one DELETE per selected job
(`custom-jobs.tsx:228-246`, `inter/index.tsx:325-343`).

### 6.2 Job detail header (`src/components/job/detail/index.tsx:268-400`)

| Status bucket | Button zh | Dialog title / description | Confirm label | API |
|---|---|---|---|---|
| NotStarted | 取消作业 | 取消作业 / 作业 {name} 将取消，是否放弃排队？ | 确认 | `DELETE /api/v1/vcjobs/{name}` |
| Running | 停止作业 | 停止作业 / 作业 {name} 将停止，请确认已经保存好所需数据。 | 停止 | `DELETE` |
| Terminated / other | 删除作业 | 删除作业 / 作业 {name} 将删除，所有数据将被清理。 | 删除 | `DELETE` |

Admin deletion on detail page uses `DELETE /api/v1/admin/vcjobs/{name}` (`apiJobDeleteForAdmin`).
Success toast `操作成功` (`jobs.successMessage`), then `router.history.back()`.

**No restart / re-submit / rerun button exists** anywhere in the portal; the substitute is 克隆 (clone) +
submit. (Only `RestartJob` appears as a `useAgentFormCapability` tool name in
`tensorflow-ps-job.tsx:123`, not a UI button.)

---

## 7. i18n

### 7.1 Files and behaviour

| Item | Value | File |
|---|---|---|
| Locale files | `zhCN`, `enUS`, `ja`, `ko` — one flat JSON per language, ~2276 keys | `src/i18n/locales/{zhCN,enUS,ja,ko}/translation.json` |
| Init | `resources: {en, zh, ja, ko}`, `fallbackLng: 'zh'` | `src/i18n/index.ts:25-53` |
| Detection | `order: ['localStorage','navigator']`, `caches: ['localStorage','sessionStorage','cookie']` (key `i18nextLng`) | `src/i18n/index.ts:43-46` |
| Key format | **flat dotted keys** (`"navigation.myJobs": "我的作业"`), resolved by i18next's `ignoreJSONStructure` fallback | as above |
| Language switch | user menu → 切换语言/Change Language → 简体中文 / English / 日本語 / 한국어 | `src/components/sidebar/nav-user.tsx:83-184` |
| Auth-specific strings | `authFeedback.*` keys with Chinese defaults in code | `src/services/auth-text.ts`, both locale files |

### 7.2 High-value label pairs (zh / en)

| Key | zh | en |
|---|---|---|
| `navigation.myJobs` | 我的作业 | My Jobs |
| `navigation.customJobs` | 自定义作业 | Custom Jobs |
| `navigation.interacitveJobs` (typo is in source) | 交互式作业 | Interactive Jobs |
| `navigation.jobTemplates` | 作业模板 | Job Templates |
| `navigation.imageManagement` / `imageCreation` / `imageList` | 镜像管理 / 镜像创建 / 镜像列表 | Image Management / Image Creation / Image List |
| `navigation.dataManagement` / `datasets` / `models` / `blocks` | 数据管理 / 数据集 / 模型 / 共享文件 | Data Management / Datasets / Models / Shared Files |
| `navigation.fileManagement` | 文件系统 | File System |
| `navigation.platformOverview` | 平台概览 | Platform Overview |
| `navigation.accountManagement` / `memberManagement` / `statistics` | 账户管理 / 成员管理 / 卡时统计 | Account / Member / Usage Statistics |
| `jobs.new.action` | 新建 | Create New |
| `jobs.new.singleJob` | 自定义作业 | Custom job |
| `jobs.new.jupyterJob` | Jupyter Lab 作业 | Jupyter Lab job |
| `jobs.new.webIDEJob` | Web IDE 作业 | Web IDE Job |
| `jobs.new.pytorchDDPJob` / `tensorflowPSJob` | PyTorch DDP 作业 / TensorFlow PS 作业 | PyTorch DDP Job / TensorFlow PS Job |
| `jobs.new.enableSysAdmin` | 为本次作业启用 SYS_ADMIN | Enable SYS_ADMIN for this job |
| `resourceForm.cpuLabel` | CPU (核数) | CPU (Number of Cores) |
| `resourceForm.memoryLabel` | 内存 (GiB) | Memory (GiB) |
| `resourceForm.gpuCountLabel` | GPU (卡数) | GPU (Card Count) |
| `resourceForm.gpuModelLabel` | GPU 型号 | GPU Model |
| `resourceForm.rdmaLabel` | 启用 RDMA | Enable RDMA |
| `resourceForm.freeResourceButton` | 空闲资源查询 | Free Resource Query |
| `imageFormField.label` | 容器镜像 | Container Image |
| `volumeMounts.cardTitle` / `fileTab` / `dataTab` / `mountSource` / `mountPoint` / `addButton` | 数据挂载 / 文件 / 数据 / 挂载源 N / 挂载点 N / 添加数据挂载 | Data Mounting / File / Data / Mount Source N / Mount Point N / Add Data Mounting |
| `envFormCard.variableName` / `variableValue` / `addButton` | 变量名 N / 变量值 N / 添加 环境变量 | Variable Name N / Variable Value N / Add 环境变量 |
| `forwardCard.title` + `forwardForm.nameLabel` / `portLabel` / `addButton` | 外部访问 / 规则名 N / 端口号 N / 添加端口转发规则 | External Access / Rule Name N / Port number N / Add Port Forwarding Rule |
| `otherOptionsFormCard.accordionTitle` | 其他选项 | Other Options |
| `otherOptionsFormCard.receiveStatusNotifications` | 接收状态通知 | Receive status notifications |
| `otherOptionsFormCard.enableCpuPinning` | 开启CPU绑核 | Enable CPU Pinning |
| `otherOptionsFormCard.targetNodeControl` | 目标节点控制 | Target Node Control |
| `otherOptionsFormCard.mode.include` / `exclude` | 白名单 / 黑名单 | Allow List / Block List |
| `tensorboard.jobForm.logDirLabel` | TensorBoard 事件目录（可选） | TensorBoard event directory (optional) |
| `resourceLimit.submitJob` / `submitting` | 提交作业 / 提交中... | Submit Job / Submitting |
| `templateInfo.jobTemplate` / `presetTemplate` / `loadedFromJob` / `jobInstructions` | 作业模板 / 预设模板 / 从作业 X 加载模板配置 / 作业说明 | Job template / Preset Template / Load template configuration from job X / Job Instructions |
| `jobs.actions.dropdown.details` / `clone` / `stop` / `delete` / `cancel` | 详情 / 克隆 / 停止 / 删除 / 取消 | Details / Clone / Stop / Delete / Cancel |
| `jobs.dialog.stop.title` / `delete.title` / `cancel.title` | 停止作业 / 删除作业 / 取消作业 | Stop Job / Delete Job / Cancel Job |
| `jobs.successMessage` | 操作成功 | Operation successful |
| `navUser.logout` / `language` / `personalPage` | 退出登录 / 切换语言 / 个人主页 | Logout / Change Language / Personal Page |
| `authFeedback.credentialsInvalid` | 账号或密码错误 | Incorrect account or password. |

### 7.3 Job status labels (for wait loops)

| Phase (API value) | zh | en |
|---|---|---|
| `Pending` | 待入队 | Awaiting admission |
| `Prequeue` | 待入队 | — |
| `Inqueue` (display-only) | 排队中 | Queueing |
| `Starting` (display-only) | 启动中 | Starting |
| `Running` | 运行中 | Running |
| `Restarting` | 重启中 | Restarting |
| `Completing` | 即将完成 | — |
| `Completed` | 已完成 | Completed |
| `Failed` | 失败 | Failed |
| `Terminated` | 已终止 | Terminated |
| `Aborted` / `Aborting` | 已中止 / 即将中止 | — |
| `Deleted` | 已停止 | — |
| `Freed` | 已释放 | — |

Labels rendered by `src/components/badge/job-phase-badge.tsx` from `jobs.statuses.*` keys.
Prefer polling the API (`GET /api/v1/vcjobs/{name}/detail` → `status`) over reading badge text.

---

## 8. Gotchas for automation

1. **Scheduler-dependent job prefix.** `JOB_URL` is read once at module load from
   `localStorage["settings"].scheduler` (`src/utils/store/index.ts:129-141`, `src/services/api/vcjob.ts:34-35`).
   Default `vcjobs`. If a deployment is colocate/sparse, XHR paths differ (`aijobs`/`spjobs`). Set the
   `settings` key before load, or read the prefix from `localStorage`.
2. **Account (queue) scope.** Most list pages are scoped by `atomUserContext.queue`; switching accounts
   (`team-switcher`) calls `POST /api/v1/auth/switch` and swaps the token pair. Job creation dropdowns
   (resources, nodes, datasets) follow the active account.
3. **Grafana metrics are iframes** — `monitor` / `gpu` tabs and 空闲资源查询 load `${config.grafana.*}` URLs.
   They are cross-origin; scraping them needs the Grafana session, not the Crater token.
4. **Live refresh.** List pages and detail poll every `REFETCH_INTERVAL = 10000` ms (`src/lib/constants.ts`).
5. **Toasts are the success signal** for create/stop/delete: `作业 <name> 创建成功`, `操作成功`, `请勿重复提交`.
6. **Layout is icon-heavy**: many actions are icon-only buttons with `tooltipContent` / `sr-only` text
   (网页终端, 外部访问, 资源监控, 容器日志, 克隆作业). Prefer `title`/tooltip text or `aria-label`, or use the
   `更多操作` dropdown which has text items.
7. **Chinese literals dominate the create forms** — an English UI will still show 作业名称 / 基本设置 /
   启动命令 / 工作目录 / 数据挂载 / 其他选项. Text selectors must accept the Chinese strings (or use
   `input[name=...]`-style attribute selectors since RHF inputs have no `name` attribute — prefer
   label-relative XPath: `//label[contains(.,'作业名称')]/following::input[1]`).
8. **Forms are React-controlled**; setting `.value` directly does not update RHF state. Use real typing or
   the native-setter + `input`/`change` event trick.
9. **Validation fires on submit**; error text appears under each field (`FormMessage`) in Chinese.
10. **No restart/rerun** — clone (`fromJob`) is the supported re-submit path.

---

## 9. Selector recipes (Playwright-style)

```text
# login
page.goto('http://<host>/auth')
page.getByRole('textbox', { name: '账号' })          # or input[autocomplete="username"]
page.getByRole('textbox', { name: '密码' })           # input[autocomplete="current-password"] (type=password)
page.locator('#acceptPrivacy').check()
page.getByRole('button', { name: '登录' }).click()   # LDAP mode: '<ldapAlias> 登录'

# token (after login)
localStorage.getItem('crater-auth-session')  -> JSON.parse(...).accessToken

# create custom job
page.goto('http://<host>/portal/jobs/custom')
page.getByRole('button', { name: /新建/ }).click()    # split button
page.getByRole('menuitem', { name: /自定义作业/ }).click()
# -> /portal/jobs/new/single-job

# fill
label('作业名称') -> input
label('CPU (核数)') -> input[type=number]
label('内存 (GiB)') -> input[type=number]
label('GPU (卡数)') -> input[type=number]
label('容器镜像') -> combobox button -> search box -> option
label('启动命令') -> textarea
label('工作目录') -> input
submit: page.getByRole('button', { name: /提交作业/ })

# stop / delete
row menu (button with aria "操作"/"Actions") -> menuitem 停止/删除 -> dialog button 停止/删除
# or direct: DELETE /api/v1/vcjobs/<jobName> with Bearer token

# logs
/portal/jobs/detail/<job>?tab=base -> pod row -> button[title="容器日志"] -> pre

# events
/portal/jobs/detail/<job>?tab=event
```

Direct-API fallback (equivalent to what the UI does):

```http
POST   /api/auth/login            {"auth":"normal","username":"…","password":"…"}
GET    /api/auth/check            Authorization: Bearer <accessToken>
POST   /api/v1/vcjobs/training    {"name":…,"resource":{…},"image":{…},"volumeMounts":[…],"envs":[…],"forwards":[…],"template":"…", …}
GET    /api/v1/vcjobs?page=1&page_size=20&sort=-createdAt&job_type=custom
GET    /api/v1/vcjobs/{name}/detail
GET    /api/v1/vcjobs/{name}/pods
GET    /api/v1/vcjobs/{name}/yaml
GET    /api/v1/vcjobs/{name}/event
GET    /api/v1/vcjobs/{name}/template
DELETE /api/v1/vcjobs/{name}      # stop / cancel / delete
```
