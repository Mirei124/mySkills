# UI fallback (browser automation)

Use the API first. The UI is the fallback for: obtaining a token, choosing a specific
GPU model card, image builds, dataset upload, interactive terminals, Grafana
monitoring, and any action the API does not expose.

The tested platform UI is Chinese with some English i18n keys. Labels below are the
ones actually rendered (zh first).

## Login and token capture

1. Open `$CRATER_URL/portal/overview`. It redirects to `/auth?redirect=...`.
2. Snapshot, then fill:
   * `账号` (username)
   * `密码` (password)
   * the privacy checkbox (`我已阅读并同意《隐私政策》`)
   * click `登录`
3. Confirm the sidebar shows the user and account (`公共账户` etc.).
4. The access token lives in `localStorage`:
   * this deployment: key `access_token`
   * newer source: key `crater-auth-session`, JSON `{accessToken, refreshToken, generation}`
   Read it only to export `CRATER_TOKEN` in the current process; never print it or
   write it to a file.

agent-browser sketch (headed browser, fresh snapshot before each action). The input
selectors are illustrative — inspect the snapshot rather than assuming attribute names,
and prefer letting the user type the password:

```bash
agent-browser open "$CRATER_URL/auth"
agent-browser snapshot -i
# fill the 账号 / 密码 fields from the snapshot refs, check the privacy box, then:
agent-browser find role button click --name "登录"
```

If the user logs in manually, wait for the portal to render, then read the token from
the page context and pass it to the API scripts through the environment.

## Create a custom / batch job

Route: `/portal/jobs/new/single-job` (自定义作业 / Custom job).

| Label | Field |
|---|---|
| 作业名称 | display name |
| CPU (核数) | cores |
| 内存 (GiB) | memory |
| 不使用 GPU / RTX PRO 5000 / RTX 4090 | GPU model cards |
| 标准半卡 / 满血整卡 | half / full card |
| 1 / 2 / 4 / 8 | GPU count shortcuts |
| 容器镜像 | image picker (`选择镜像` opens the list; click the image row) |
| bash 普通用户 | shell (keep the default) |
| 启动命令 | command |
| 工作目录 | working directory |
| 数据挂载 | mounts; `添加 数据挂载` |
| 外部访问 | port forwards |
| 环境变量 | env vars |
| 其他选项 | alert / CPU pinning / node whitelist |
| 提交作业 | submit |

After submit, the toast is `作业 <name> 创建成功` and the browser navigates to
`/portal/jobs/custom`. Verify the job in the list before treating it as created.

Jupyter / Web IDE: `/portal/jobs/new/jupyter-job` and `/portal/jobs/new/webide-job`.
They have no command field; the image entrypoint starts the platform service.

## Inspect and manage a job

* List: `/portal/jobs/custom` and `/portal/jobs/inter`. Filters: 类型, 状态, search.
* Detail: `/portal/jobs/detail/<jobName>`.
  * 基本信息 — pods, node, IP, per-pod log / terminal / monitor actions.
  * 作业配置 — YAML and `克隆` (clone).
  * 作业事件 — events (last hour).
  * 基础监控 / 加速卡监控 — Grafana iframes; no API.
* Actions:
  * `停止` / `停止作业` — confirmation `作业 X 将停止，请确认已经保存好所需数据。`
  * `取消` — queued job.
  * `删除` / `删除作业` — permanent.
  * `克隆` — opens the create form prefilled from the job.

Always confirm the job name and owner before clicking a destructive action. The list
contains other users' jobs when the account is shared.

## Images

* `/portal/env/images` (镜像列表) — list, search, copy link, tags, share, import.
* `/portal/env/registry` (镜像制作) — build from Python+CUDA, an existing image,
  Dockerfile, or envd. Build statuses: 等待中 → 构建中 → 成功/失败; logs and generated
  Dockerfile are available in the detail.
* `导入镜像` registers an existing `registry/ns/name:tag` link without building.

The REST build endpoints exist (`POST /api/v1/images/kaniko|dockerfile|envd`), but
build permission (`imageBuild` capability) and registry configuration were not verified
on the test deployment. If an API build is rejected, use this page.

## Datasets and files

* `/portal/data/datasets` — create a dataset from an existing folder or download from
  ModelScope/HuggingFace; detail shows the logical mount path to paste into a job.
* `/portal/files` — 公共空间 public / 账户空间 account / 用户空间 user. Web upload is
  limited to 1 GB per file; larger transfers go through Jupyter, scp or the CLI.
* `/portal/data/models` and `/portal/data/blocks` (shared files) are adjacent features.

Dataset creation, uploads and shares are not exercised by the API scripts. Use the UI
and then reference the dataset by ID in a job spec (`"dataset_id"`).

## SSH and terminal

* Detail → `SSH 连接` calls `POST /api/v1/vcjobs/{jobName}/ssh` and shows the host,
  port and key instructions. The image must run sshd.
* Per-pod `网页终端` is a WebSocket terminal; browser only for practical purposes.
* For VSCode Remote-SSH, add a NodePort forward for port 22 and use the node IP and
  30000–32767 port shown in the dialog.

## Browser automation cautions

* The UI is a React SPA; refs from one snapshot go stale after navigation. Re-snapshot
  after every page change and prefer visible text (`find text "提交作业"`) when refs
  are unreliable.
* Do not use network mocking or fetch/XHR patching against the production platform
  unless you are only observing. A patched submit can create a real job.
* GPU cards can silently request a half card or a whole card. Check the resulting
  resources in the job detail before walking away.
