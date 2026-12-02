#!/usr/bin/env python3
"""Command-line interface for the Crater GPU-cluster platform.

Every command prints one JSON object to stdout on success and one JSON object
to stderr on failure. Credentials come only from the environment:

  CRATER_URL       Base URL, e.g. https://crater.example.org
  CRATER_TOKEN     Access token (preferred)
  CRATER_USERNAME  Optional username (password login)
  CRATER_PASSWORD  Optional password

Examples:
  python3 crater.py auth check
  python3 crater.py quota
  python3 crater.py jobs list --status Running --type custom
  python3 crater.py jobs create --file job.json --dry-run
  python3 crater.py jobs create --file job.json --yes
  python3 crater.py jobs logs sg-alice-260101-abcd --tail 200
  python3 crater.py jobs stop sg-alice-260101-abcd --yes
  python3 crater.py jobs delete sg-alice-260101-abcd --yes
  python3 crater.py jobs resubmit sg-alice-260101-abcd --name retry-1 --yes
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from typing import Any, Dict, List, Optional

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from crater_client import (  # noqa: E402
    JOB_TERMINAL_STATUSES,
    CraterClient,
    CraterError,
    CraterSafetyError,
    CraterUsageError,
    emit,
    fail,
    template_to_spec,
)


def load_spec(path: str) -> Dict[str, Any]:
    try:
        with open(path, "r", encoding="utf-8") as handle:
            spec = json.load(handle)
    except FileNotFoundError:
        raise CraterUsageError(f"spec file not found: {path}")
    except json.JSONDecodeError as exc:
        raise CraterUsageError(f"spec file is not valid JSON: {exc}")
    if not isinstance(spec, dict):
        raise CraterUsageError("job spec must be a JSON object")
    return spec


def require_yes(args: argparse.Namespace, action: str, target: str = "") -> None:
    if getattr(args, "yes", False):
        return
    suffix = f" {target}" if target else ""
    raise CraterSafetyError(
        f"confirmation required before {action}{suffix}. Review the planned change "
        "with the user (and run with --dry-run where available), then rerun with --yes.")


def build_client(args: argparse.Namespace) -> CraterClient:
    return CraterClient(base_url=args.url, timeout=args.timeout,
                        insecure=args.insecure)


def cmd_auth(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    if args.auth_command == "mode":
        return {"mode": client.auth_mode()}
    data = client.whoami()
    return {"user": data.get("user"), "context": data.get("context"),
            "version": data.get("version")}


def quota_summary(client: CraterClient) -> Dict[str, Any]:
    quota = client.quota()
    context = quota.get("context") or {}
    usage = quota.get("usage") or {}
    accounts = quota.get("accounts")
    if not isinstance(accounts, list):
        accounts = []
    current = (context.get("context") or {}).get("queue") if isinstance(context, dict) else None
    display = next((a.get("nickname") for a in accounts if a.get("name") == current), None)
    return {
        "instance": client.base_url,
        "user": ((context.get("user") or {}).get("name") if isinstance(context, dict) else None),
        "queue": current,
        "queueDisplay": display,
        "accounts": accounts,
        "quota": quota.get("quota"),
        "usage": usage,
        "gpu_resources": quota.get("gpu_resources"),
    }


def safe_quota_summary(client: CraterClient) -> Dict[str, Any]:
    """Attach quota to a completed write without turning success into failure."""
    try:
        return quota_summary(client)
    except CraterError as exc:
        return {"error": exc.message}


def cmd_quota(args: argparse.Namespace) -> Dict[str, Any]:
    return quota_summary(build_client(args))


def cmd_jobs_list(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    return client.list_jobs(page=args.page, page_size=args.page_size,
                            search=args.search, job_types=args.type,
                            statuses=args.status, phases=args.phase,
                            days=args.days, sort=args.sort, all_users=args.all)


def cmd_jobs_get(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    result: Dict[str, Any] = {
        "jobName": job_name,
        "detail": client.job_detail(job_name),
        "pods": client.job_pods(job_name),
    }
    if args.events:
        result["events"] = client.job_events(job_name)
    if args.yaml:
        result["yaml"] = client.job_yaml(job_name)
    if args.template:
        result["template"] = client.job_template(job_name)
    return result


def cmd_jobs_logs(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    return client.job_logs(job_name, pod=args.pod, container=args.container,
                           tail=args.tail, previous=args.previous,
                           timestamps=args.timestamps)


def cmd_jobs_create(args: argparse.Namespace) -> Dict[str, Any]:
    spec = load_spec(args.file)
    if args.name is not None:
        spec["name"] = args.name
    if args.job_command is not None:
        spec["command"] = args.job_command
    if args.working_dir is not None:
        spec["working_dir"] = args.working_dir
    if args.cpu is not None:
        spec["cpu"] = args.cpu
    if args.memory is not None:
        spec["memory"] = args.memory
    if args.gpu is not None:
        spec["gpu"] = args.gpu

    client = build_client(args)
    if not args.dry_run:
        require_yes(args, "creating job", str(spec.get("name") or ""))
    result = client.create_job(spec, dry_run=args.dry_run)
    result["quota"] = (quota_summary(client) if args.dry_run
                       else safe_quota_summary(client))
    return result


def cmd_jobs_stop(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    detail = client.job_detail(job_name)
    status = detail.get("status")
    if status in JOB_TERMINAL_STATUSES:
        raise CraterUsageError(
            f"job {job_name} is already {status}; use `jobs delete` to remove its record")
    if args.dry_run:
        return {"dryRun": True, "action": "stop", "jobName": job_name,
                "name": detail.get("name"), "status": detail.get("status")}
    require_yes(args, "stopping job", job_name)
    return client.stop_job(job_name)


def cmd_jobs_delete(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    detail = client.job_detail(job_name)
    if args.dry_run:
        return {"dryRun": True, "action": "delete", "jobName": job_name,
                "name": detail.get("name"), "status": detail.get("status"),
                "purgeRecord": not args.keep_record}
    require_yes(args, "deleting job", job_name)
    return client.delete_job(job_name, purge=not args.keep_record)


def cmd_jobs_ssh(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    detail = client.job_detail(job_name)
    if detail.get("status") != "Running":
        raise CraterUsageError(
            f"job {job_name} is {detail.get('status')}; SSH is only available while Running")
    return {"jobName": job_name, "ssh": client.open_ssh(job_name)}


def cmd_jobs_snapshot(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    detail = client.job_detail(job_name)
    if detail.get("status") != "Running":
        raise CraterUsageError(
            f"job {job_name} is {detail.get('status')}; snapshots require a Running job")
    if args.dry_run:
        return {"dryRun": True, "action": "snapshot", "jobName": job_name,
                "name": detail.get("name")}
    require_yes(args, "saving an image from job", job_name)
    return {"jobName": job_name, "image": client.snapshot_job(job_name)}


def cmd_jobs_resubmit(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    job_name = client.resolve_job(args.job)
    template = client.job_template(job_name)
    spec = template_to_spec(template, new_name=args.name)
    if args.dry_run:
        return {"dryRun": True, "action": "resubmit", "source": job_name,
                "spec": spec, "quota": quota_summary(client)}
    require_yes(args, "resubmitting job", job_name)
    result = client.create_job(spec, dry_run=False)
    result["quota"] = safe_quota_summary(client)
    return result


def cmd_images(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    return {"images": client.images(task_type=args.type, all_images=args.all,
                                    page_size=args.page_size)}


def cmd_datasets(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    return {"datasets": client.datasets()}


def cmd_files(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    return {"path": args.path, "entries": client.files(args.path)}


def cmd_nodes(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    if args.name:
        return {"node": args.name, "gpu": client.node_gpus(args.name)}
    nodes = client.nodes()
    summary = []
    for node in nodes:
        capacity = node.get("capacity") or {}
        allocatable = node.get("allocatable") or {}
        used = node.get("used") or {}
        gpu_total = int(capacity.get("nvidia.com/gpu") or 0)
        gpu_allocatable = int(allocatable.get("nvidia.com/gpu") or 0)
        gpu_used = int(used.get("nvidia.com/gpu") or 0)
        gpu_free = max(0, gpu_allocatable - gpu_used)
        summary.append({
            "name": node.get("name"), "status": node.get("status"),
            "role": node.get("role"), "gpuTotal": gpu_total,
            "gpuAllocatable": gpu_allocatable, "gpuUsed": gpu_used,
            "gpuFree": gpu_free,
            "capacity": {k: capacity.get(k) for k in
                         ("cpu", "memory", "nvidia.com/gpu", "nvidia.com/gpumem")},
            "used": used,
        })
    return {"nodes": summary}


def cmd_resources(args: argparse.Namespace) -> Dict[str, Any]:
    client = build_client(args)
    resources = client.gpu_resources()
    nodes = client.nodes()
    gpu_nodes = []
    for node in nodes:
        capacity = node.get("allocatable") or node.get("capacity") or {}
        allocatable = int(capacity.get("nvidia.com/gpu") or 0)
        if not allocatable:
            continue
        used = int((node.get("used") or {}).get("nvidia.com/gpu") or 0)
        total = int((node.get("capacity") or {}).get("nvidia.com/gpu") or allocatable)
        free = max(0, allocatable - used)
        try:
            info = client.node_gpus(node["name"]) or {}
        except CraterError:
            info = {}
        gpu_nodes.append({
            "name": node.get("name"), "gpuTotal": total,
            "gpuAllocatable": allocatable, "gpuUsed": used, "gpuFree": free,
            "gpuProduct": info.get("gpuProduct"), "gpuMemory": info.get("gpuMemory"),
            "gpuArch": info.get("gpuArch"), "cudaVersion": info.get("cudaVersion"),
            "gpuDevices": info.get("gpuDevices"),
        })
    return {"resources": resources, "gpuNodes": gpu_nodes,
            "usage": client.resource_summary()}


class CraterArgumentParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise CraterUsageError(f"{message} (run with --help for usage)")


def build_parser() -> argparse.ArgumentParser:
    parser = CraterArgumentParser(
        prog="crater.py",
        description="Crater platform CLI (REST API). Credentials come from "
                    "CRATER_URL and CRATER_TOKEN, or CRATER_USERNAME/CRATER_PASSWORD.")
    parser.add_argument("--url", help="override CRATER_URL")
    parser.add_argument("--insecure", action="store_true", help="skip TLS verification")
    parser.add_argument("--timeout", type=int, default=30)
    sub = parser.add_subparsers(dest="command", required=True,
                                parser_class=CraterArgumentParser)

    auth = sub.add_parser("auth", help="verify credentials")
    auth_sub = auth.add_subparsers(dest="auth_command", required=True)
    check = auth_sub.add_parser("check", help="show current user and account")
    check.set_defaults(func=cmd_auth)
    mode = auth_sub.add_parser("mode", help="show enabled login methods")
    mode.set_defaults(func=cmd_auth)

    quota = sub.add_parser("quota", help="account, queue, quota and usage summary")
    quota.set_defaults(func=cmd_quota)

    jobs = sub.add_parser("jobs", help="list, inspect and manage jobs")
    jobs_sub = jobs.add_subparsers(dest="jobs_command", required=True)

    jobs_list = jobs_sub.add_parser("list", help="list my jobs")
    jobs_list.add_argument("--search", help="match display name or jobName")
    jobs_list.add_argument("--type", action="append",
                           choices=["custom", "jupyter", "webide", "pytorch", "tensorflow"])
    jobs_list.add_argument("--status", action="append",
                           help="status, e.g. Running, Pending, Inqueue, Completed, Deleted")
    jobs_list.add_argument("--phase", action="append",
                           help="raw phase filter (newer API versions; usually not needed)")
    jobs_list.add_argument("--days", type=int, help="-1 for all time")
    jobs_list.add_argument("--page", type=int, default=1)
    jobs_list.add_argument("--page-size", type=int, default=20)
    jobs_list.add_argument("--sort", help="e.g. --sort=-createdAt (the '=' is required "
                                           "for values starting with '-')")
    jobs_list.add_argument("--all", action="store_true", help="all users' jobs")
    jobs_list.set_defaults(func=cmd_jobs_list)

    jobs_get = jobs_sub.add_parser("get", help="job detail and pods")
    jobs_get.add_argument("job")
    jobs_get.add_argument("--events", action="store_true")
    jobs_get.add_argument("--yaml", action="store_true")
    jobs_get.add_argument("--template", action="store_true")
    jobs_get.set_defaults(func=cmd_jobs_get)

    jobs_logs = jobs_sub.add_parser("logs", help="read a pod log snapshot")
    jobs_logs.add_argument("job")
    jobs_logs.add_argument("--pod")
    jobs_logs.add_argument("--container")
    jobs_logs.add_argument("--tail", type=int, default=200)
    jobs_logs.add_argument("--previous", action="store_true")
    jobs_logs.add_argument("--timestamps", action="store_true")
    jobs_logs.set_defaults(func=cmd_jobs_logs)

    jobs_create = jobs_sub.add_parser("create", help="create a job from a JSON spec")
    jobs_create.add_argument("--file", required=True)
    jobs_create.add_argument("--name")
    jobs_create.add_argument("--command", dest="job_command")
    jobs_create.add_argument("--working-dir")
    jobs_create.add_argument("--cpu")
    jobs_create.add_argument("--memory")
    jobs_create.add_argument("--gpu", type=int)
    jobs_create.add_argument("--dry-run", action="store_true",
                             help="print the exact API payload and quota; creates nothing")
    jobs_create.add_argument("--yes", action="store_true",
                             help="confirm that the user approved the resource request")
    jobs_create.set_defaults(func=cmd_jobs_create)

    jobs_stop = jobs_sub.add_parser("stop", help="stop a job (DELETE once; keeps metadata)")
    jobs_stop.add_argument("job")
    jobs_stop.add_argument("--dry-run", action="store_true")
    jobs_stop.add_argument("--yes", action="store_true")
    jobs_stop.set_defaults(func=cmd_jobs_stop)

    jobs_delete = jobs_sub.add_parser("delete", help="stop and purge a job record")
    jobs_delete.add_argument("job")
    jobs_delete.add_argument("--keep-record", action="store_true",
                             help="stop only; keep the Deleted metadata row")
    jobs_delete.add_argument("--dry-run", action="store_true")
    jobs_delete.add_argument("--yes", action="store_true")
    jobs_delete.set_defaults(func=cmd_jobs_delete)

    jobs_ssh = jobs_sub.add_parser("ssh", help="enable SSH for a running job and show ip:port")
    jobs_ssh.add_argument("job")
    jobs_ssh.set_defaults(func=cmd_jobs_ssh)

    jobs_snapshot = jobs_sub.add_parser(
        "snapshot", help="save a running container as a new image")
    jobs_snapshot.add_argument("job")
    jobs_snapshot.add_argument("--dry-run", action="store_true")
    jobs_snapshot.add_argument("--yes", action="store_true")
    jobs_snapshot.set_defaults(func=cmd_jobs_snapshot)

    jobs_resubmit = jobs_sub.add_parser("resubmit", help="clone a job template and create it again")
    jobs_resubmit.add_argument("job")
    jobs_resubmit.add_argument("--name", help="new display name (defaults to the old name)")
    jobs_resubmit.add_argument("--dry-run", action="store_true")
    jobs_resubmit.add_argument("--yes", action="store_true")
    jobs_resubmit.set_defaults(func=cmd_jobs_resubmit)

    images = sub.add_parser("images", help="list available images")
    images.add_argument("action", nargs="?", default="list", choices=["list"])
    images.add_argument("--type", help="jupyter, webide, custom, pytorch, tensorflow")
    images.add_argument("--all", action="store_true", help="all visible image records")
    images.add_argument("--page-size", type=int, default=50)
    images.set_defaults(func=cmd_images)

    datasets = sub.add_parser("datasets", help="list my datasets")
    datasets.set_defaults(func=cmd_datasets)

    files = sub.add_parser("files", help="list a file-system directory")
    files.add_argument("path", nargs="?", default="")
    files.set_defaults(func=cmd_files)

    resources = sub.add_parser("resources", help="GPU inventory and current usage")
    resources.set_defaults(func=cmd_resources)

    nodes = sub.add_parser("nodes", help="node inventory or one node's GPUs")
    nodes.add_argument("name", nargs="?")
    nodes.set_defaults(func=cmd_nodes)

    return parser


def main(argv: Optional[List[str]] = None) -> int:
    parser = build_parser()
    try:
        args = parser.parse_args(argv)
        data = args.func(args)
        emit({"ok": True, "command": args.command, "data": data})
        return 0
    except CraterError as exc:
        return fail(exc)
    except KeyboardInterrupt:
        sys.stderr.write("crater: interrupted\n")
        return 130
    except Exception as exc:  # keep the CLI contract even for unexpected bugs
        return fail(CraterError(f"unexpected error: {type(exc).__name__}: {exc}"))


if __name__ == "__main__":
    sys.exit(main())
