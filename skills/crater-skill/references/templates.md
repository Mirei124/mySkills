# Job templates and spec format

`scripts/crater.py jobs create --file <spec.json>` accepts the friendly spec below
and converts it to the Crater API body. Always run with `--dry-run` first: it prints
the exact API payload and the current quota/usage without creating anything.

## Spec fields

| Field | Type | Default | Notes |
|---|---|---|---|
| `name` | string | required | display name, ≤ 40 characters; may repeat |
| `type` | string | `custom` | `custom`, `jupyter`, `webide`, `pytorch`, `tensorflow` |
| `image` | string or object | required | image link or `{"imageLink","archs"}` |
| `cpu` | number/string | `1` | CPU cores |
| `memory` | number/string | `2` | GiB when plain number; accepts `16Gi`, `512Mi` |
| `gpu` | number or object | `0` | see below |
| `command` | string | `""` | custom jobs only; runs as `shell -c command` |
| `shell` | string | `/crater-start.sh` | custom jobs only |
| `working_dir` | string | `/home/<user>` | required by the backend for custom jobs |
| `env` | object or list | `{}` | `{"K":"V"}` or `[{"name","value"}]` |
| `mounts` | list | `[]` | see mounts below; no home mount is added automatically |
| `forwards` | list | `[]` | `{"name":"http","port":8888,"type":1}` |
| `node_selector` | object | disabled | `{"enable":true,"mode":"include","nodes":["node-1"]}` |
| `alert` | bool | `false` | email must be verified |
| `cpu_pinning` | bool | `false` | |
| `sys_admin` | bool | `false` | admin-granted capability only |
| `tasks` | list | — | only for `pytorch`/`tensorflow` |

GPU forms:

```json
"gpu": 1
"gpu": {"count": 4, "model": "nvidia.com/gpu"}
"gpu": {"count": 1, "model": "nvidia.com/gpu",
        "vgpu": {"resources": {"nvidia.com/gpumem": "12k", "nvidia.com/gpucores": "50"}}}
```

Mounts:

```json
"mounts": [
  {"type": 1, "source": "user", "mountPath": "/home/alice"},
  {"type": 2, "dataset_id": 12, "mountPath": "/data/imagenet"}
]
```

String shorthand also works: `"user:/home/alice"`, `"dataset:12:/data/imagenet"`.

## 1. Minimal batch job (connectivity / smoke test)

```json
{
  "name": "smoke-test",
  "type": "custom",
  "image": "<image from `crater.py images list`>",
  "cpu": 1,
  "memory": 2,
  "command": "nvidia-smi; echo done",
  "working_dir": "/home/<user>",
  "mounts": [{"type": 1, "source": "user", "mountPath": "/home/<user>"}]
}
```

## 2. Single-GPU training with a dataset and environment

```json
{
  "name": "qwen-lora-run1",
  "type": "custom",
  "image": "registry.example.org/pytorch-cu128:v1.0",
  "cpu": 8,
  "memory": 32,
  "gpu": 1,
  "command": "python train.py --epochs 3 --output /home/alice/out/run1",
  "working_dir": "/home/alice/proj",
  "env": {
    "HF_HOME": "/home/alice/.cache/huggingface",
    "WANDB_MODE": "offline"
  },
  "mounts": [
    {"type": 1, "source": "user", "mountPath": "/home/alice"},
    {"type": 2, "dataset_id": 12, "mountPath": "/data/imagenet"}
  ]
}
```

## 3. Multi-GPU, single node (DDP)

```json
{
  "name": "ddp-4gpu",
  "type": "custom",
  "image": "registry.example.org/pytorch-cu128:v1.0",
  "cpu": 32,
  "memory": 128,
  "gpu": 4,
  "command": "torchrun --standalone --nproc_per_node=4 train_ddp.py",
  "working_dir": "/home/alice/proj",
  "mounts": [{"type": 1, "source": "user", "mountPath": "/home/alice"}]
}
```

The per-job GPU cap is `amountSingleMax` from `crater.py resources` (8 on the test
cluster). Requesting more than the cap fails at admission.

## 4. Interactive Jupyter Lab

```json
{
  "name": "alice-playground",
  "type": "jupyter",
  "image": "registry.example.org/pytorch-cu128:v1.0",
  "cpu": 4,
  "memory": 16,
  "gpu": 1,
  "env": {"JUPYTER_ENABLE_LAB": "yes"},
  "mounts": [{"type": 1, "source": "user", "mountPath": "/home/alice"}]
}
```

After creation, the UI exposes Jupyter at `/ingress/jupyter/<jobName>`; the API token
is available from `GET /api/v1/vcjobs/<jobName>/token`. Jupyter jobs queued more than
five minutes without resources are auto-cancelled.

Web IDE is the same spec with `"type": "webide"`; connect via
`/ingress/webide/<jobName>`.

## 5. Half-card vGPU

```json
{
  "name": "small-inference",
  "type": "custom",
  "image": "registry.example.org/pytorch-cu128:v1.0",
  "cpu": 2,
  "memory": 8,
  "gpu": {"count": 1, "model": "nvidia.com/gpu",
          "vgpu": {"resources": {"nvidia.com/gpumem": "12k", "nvidia.com/gpucores": "50"}}},
  "command": "python serve.py",
  "working_dir": "/home/alice"
}
```

The exact vGPU resource names and values depend on the GPU model. Read
`GET /api/v1/resources/{id}/vgpu` first. If the request is rejected, use the UI's
半卡/整卡 cards, then inspect the running job's YAML to copy the resource map.

## 6. Multi-node PyTorch (implemented, not tested here)

```json
{
  "name": "ddp-2x2",
  "type": "pytorch",
  "tasks": [{
    "name": "worker",
    "replicas": 2,
    "resource": {"cpu": "8", "memory": "32Gi", "nvidia.com/gpu": "2"},
    "image": {"imageLink": "registry.example.org/pytorch-cu128:v1.0",
              "archs": ["linux/amd64"]},
    "command": "torchrun --nnodes=2 --nproc_per_node=2 train.py",
    "workingDir": "/home/alice/proj",
    "ports": [{"name": "http", "port": 8080}]
  }],
  "env": {"MASTER_PORT": "29500"},
  "mounts": [{"type": 1, "source": "user", "mountPath": "/home/alice"}]
}
```

Create it, then read the pods and logs to confirm the rendezvous configuration. The
correct environment variables depend on the platform image; do not assume this
example is complete.

## 7. Copy an existing job

```bash
python3 scripts/crater.py jobs resubmit <job> --name <new-name> --dry-run
python3 scripts/crater.py jobs resubmit <job> --name <new-name> --yes
```

This reads the stored form template, replaces the display name, converts it back to a
spec and POSTs it. It only works when the source job has a non-empty template
(UI-created jobs do; API-created jobs with `"template": ""` do not).
