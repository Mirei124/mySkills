#!/usr/bin/env python3
"""HTTP client and helpers for the Crater GPU-cluster platform.

Python 3.8+ standard library only. Credentials are read from the environment
and kept in memory; nothing is written to disk.

Environment:
  CRATER_URL       Base URL of the Crater instance (required unless --url).
  CRATER_TOKEN     Access token (preferred). Obtain it from your browser session
                   or your platform administrator.
  CRATER_USERNAME  Optional username for password login.
  CRATER_PASSWORD  Optional password (used only in memory).
  CRATER_AUTH_TYPE Optional "normal" (default) or "ldap".
  CRATER_INSECURE  Set to 1 to skip TLS verification (self-signed labs).

The API wraps every response in {"code": 0, "data": ..., "msg": ""}.
Non-zero codes raise CraterError; 401/40101/40102 raise CraterAuthError.
"""

from __future__ import annotations

import base64
import json
import os
import ssl
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Dict, Iterable, List, Optional, Sequence, Tuple

DEFAULT_TIMEOUT = 30
JOB_TERMINAL_STATUSES = frozenset({
    "Completed", "Succeeded", "Failed", "Deleted", "Freed", "Preempted",
    "Aborted", "Terminated",
})
EXIT_OK = 0
EXIT_USAGE = 2
EXIT_AUTH = 3
EXIT_NOT_FOUND = 4
EXIT_API = 5
EXIT_SAFETY = 6
EXIT_NETWORK = 7

JOB_CREATE_PATHS = {
    "custom": "training",
    "training": "training",
    "jupyter": "jupyter",
    "webide": "webide",
    "pytorch": "pytorch",
    "tensorflow": "tensorflow",
}


class CraterError(Exception):
    """Base error for Crater API failures."""

    kind = "api"
    exit_code = EXIT_API

    def __init__(self, message: str, code: Any = None, status: Optional[int] = None,
                 details: Any = None) -> None:
        super().__init__(message)
        self.message = message
        self.code = code
        self.status = status
        self.details = details

    def to_dict(self) -> Dict[str, Any]:
        out: Dict[str, Any] = {"type": self.kind, "message": self.message}
        if self.code is not None:
            out["code"] = self.code
        if self.status is not None:
            out["http_status"] = self.status
        if self.details is not None:
            out["details"] = self.details
        return out


class CraterAuthError(CraterError):
    kind = "auth"
    exit_code = EXIT_AUTH


class CraterNotFound(CraterError):
    kind = "not_found"
    exit_code = EXIT_NOT_FOUND


class CraterUsageError(CraterError):
    kind = "usage"
    exit_code = EXIT_USAGE


class CraterSafetyError(CraterError):
    kind = "safety"
    exit_code = EXIT_SAFETY


class CraterNetworkError(CraterError):
    kind = "network"
    exit_code = EXIT_NETWORK


def _env(name: str) -> Optional[str]:
    value = os.environ.get(name)
    return value.strip() if value and value.strip() else None


def _ssl_context(insecure: bool) -> ssl.SSLContext:
    if insecure or _env("CRATER_INSECURE") in {"1", "true", "yes"}:
        return ssl._create_unverified_context()
    return ssl.create_default_context()


def _b64_decode(text: str) -> str:
    """Crater returns pod logs as a base64 string. Fall back to plain text."""
    compact = "".join(text.split())
    if not compact:
        return ""
    try:
        return base64.b64decode(compact, validate=True).decode("utf-8", "replace")
    except Exception:
        try:
            return base64.b64decode(compact).decode("utf-8", "replace")
        except Exception:
            return text


def _as_int(value: Any, field: str) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        raise CraterUsageError(f"{field} must be an integer, got {value!r}")


def _memory_quantity(value: Any) -> str:
    """Accept 16, "16", "16Gi", "512Mi" and return a Kubernetes quantity."""
    if value is None:
        raise CraterUsageError("memory is required")
    if isinstance(value, (int, float)):
        return f"{int(value)}Gi"
    text = str(value).strip()
    if not text:
        raise CraterUsageError("memory is required")
    if text.isdigit():
        return f"{text}Gi"
    if any(text.endswith(suffix) for suffix in ("Ki", "Mi", "Gi", "Ti", "k", "M", "G", "T")):
        return text
    try:
        float(text)
    except ValueError:
        raise CraterUsageError(f"invalid memory quantity: {value!r}")
    return f"{text}Gi"


def _gpu_resources(gpu: Any) -> Dict[str, str]:
    """Translate a spec-level gpu value into Kubernetes extended resources.

    Accepted forms:
      1 | {"count": 1, "model": "nvidia.com/gpu"}
      {"count": 1, "vgpu": {"resources": {"nvidia.com/gpumem": "12k", "nvidia.com/gpucores": "50"}}}
      {"count": 1, "vgpu": {"gpumem": "12k", "gpucores": "50"}}
    """
    if gpu in (None, 0, "0", False):
        return {}
    if isinstance(gpu, int) or str(gpu).isdigit():
        count = _as_int(gpu, "gpu")
        if count < 0:
            raise CraterUsageError("gpu count must be zero or greater")
        if count == 0:
            return {}
        return {"nvidia.com/gpu": str(count)}
    if not isinstance(gpu, dict):
        raise CraterUsageError("gpu must be a number or an object")

    count = _as_int(gpu.get("count", 1), "gpu.count")
    if count < 0:
        raise CraterUsageError("gpu count must be zero or greater")
    if count == 0:
        return {}
    model = gpu.get("model") or "nvidia.com/gpu"
    resources: Dict[str, str] = {model: str(count)}

    vgpu = gpu.get("vgpu")
    if isinstance(vgpu, dict) and vgpu.get("enabled", True):
        extra = vgpu.get("resources") or {}
        if isinstance(extra, dict):
            for key, value in extra.items():
                resources[key] = str(value)
        for key, field in (("nvidia.com/gpumem", "gpumem"), ("nvidia.com/gpucores", "gpucores")):
            if field in vgpu and key not in resources:
                resources[key] = str(vgpu[field])

    rdma = gpu.get("rdma")
    if isinstance(rdma, dict) and rdma.get("enabled") and rdma.get("resource"):
        resources[rdma["resource"]] = str(rdma.get("count", 1))
    return resources


def _normalise_envs(envs: Any) -> List[Dict[str, str]]:
    if not envs:
        return []
    if isinstance(envs, dict):
        return [{"name": str(k), "value": str(v)} for k, v in envs.items()]
    result = []
    for item in envs:
        if isinstance(item, str) and "=" in item:
            name, value = item.split("=", 1)
        elif isinstance(item, dict) and "name" in item:
            name, value = item["name"], item.get("value", "")
        else:
            raise CraterUsageError(f"invalid env entry: {item!r}")
        result.append({"name": str(name), "value": str(value)})
    return result


def _normalise_mounts(mounts: Any) -> List[Dict[str, Any]]:
    result: List[Dict[str, Any]] = []
    for item in mounts or []:
        if isinstance(item, str):
            # "user:/home/me" or "dataset:12:/data"
            parts = item.split(":")
            if parts[0] == "dataset" and len(parts) >= 3:
                result.append({"type": 2, "datasetID": _as_int(parts[1], "dataset id"),
                               "subPath": "", "mountPath": parts[2]})
            elif parts[0] in {"user", "account", "public"} and len(parts) >= 2:
                result.append({"type": 1, "subPath": parts[0], "mountPath": parts[1]})
            else:
                raise CraterUsageError(
                    f"invalid mount {item!r}; use 'user:/path', 'account:/path', "
                    "'public:/path' or 'dataset:<id>:/path'")
            continue
        if not isinstance(item, dict):
            raise CraterUsageError(f"invalid mount entry: {item!r}")
        mount_path = item.get("mountPath") or item.get("mount_path")
        if not mount_path:
            raise CraterUsageError(f"mount entry needs mountPath: {item!r}")
        if item.get("type") == 2 or "datasetID" in item or "dataset_id" in item:
            dataset_id = item.get("datasetID", item.get("dataset_id"))
            result.append({"type": 2, "datasetID": _as_int(dataset_id, "dataset id"),
                           "subPath": item.get("subPath", ""), "mountPath": mount_path})
        else:
            source = item.get("subPath") or item.get("source") or "user"
            result.append({"type": 1, "subPath": source, "mountPath": mount_path})
    return result


def _normalise_forwards(forwards: Any) -> List[Dict[str, Any]]:
    result = []
    for item in forwards or []:
        if not isinstance(item, dict):
            raise CraterUsageError(f"invalid forward entry: {item!r}")
        port = item.get("port")
        if port is None:
            raise CraterUsageError("forward entry needs a port")
        result.append({
            "type": _as_int(item.get("type", 1), "forward.type"),
            "name": str(item.get("name") or f"port-{port}"),
            "port": _as_int(port, "forward.port"),
        })
    return result


def _node_selectors(node_selector: Any) -> List[Dict[str, Any]]:
    if not node_selector:
        return []
    if isinstance(node_selector, list):
        return node_selector
    if not isinstance(node_selector, dict):
        raise CraterUsageError("node_selector must be an object or a list")
    if not node_selector.get("enable"):
        return []
    nodes = node_selector.get("nodes") or []
    if not nodes:
        return []
    operator = "NotIn" if node_selector.get("mode") == "exclude" else "In"
    return [{"key": "kubernetes.io/hostname", "operator": operator,
             "values": [str(n) for n in nodes]}]


def _image_object(image: Any) -> Dict[str, Any]:
    if isinstance(image, str) and image.strip():
        return {"imageLink": image.strip(), "archs": ["linux/amd64"]}
    if isinstance(image, dict) and image.get("imageLink"):
        return {"imageLink": image["imageLink"],
                "archs": image.get("archs") or ["linux/amd64"]}
    raise CraterUsageError("image is required (string link or {'imageLink','archs'})")


def build_create_payload(spec: Dict[str, Any], default_working_dir: Optional[str] = None) -> Tuple[str, Dict[str, Any]]:
    """Convert a friendly job spec into (endpoint_path, API body)."""
    if not isinstance(spec, dict):
        raise CraterUsageError("job spec must be a JSON object")
    name = str(spec.get("name") or spec.get("jobName") or "").strip()
    if not name:
        raise CraterUsageError("name is required")
    if len(name) > 40:
        raise CraterUsageError("name must be at most 40 characters (Crater form limit)")

    job_type = str(spec.get("type") or spec.get("jobType") or "custom").lower()
    job_type = "custom" if job_type == "training" else job_type
    if job_type not in JOB_CREATE_PATHS:
        raise CraterUsageError(
            f"unsupported type {job_type!r}; use custom, jupyter, webide, pytorch or tensorflow")

    image = _image_object(spec["image"]) if spec.get("image") else None
    resource: Dict[str, str] = {
        "cpu": str(spec.get("cpu", 1)),
        "memory": _memory_quantity(spec.get("memory", 2)),
    }
    resource.update(_gpu_resources(spec.get("gpu")))

    selectors = list(spec.get("selectors") or [])
    selectors.extend(_node_selectors(spec.get("node_selector")))
    common: Dict[str, Any] = {
        "name": name,
        "volumeMounts": _normalise_mounts(spec.get("mounts")),
        "envs": _normalise_envs(spec.get("env")),
        "selectors": selectors,
        "alertEnabled": bool(spec.get("alert", False)),
        "cpuPinningEnabled": bool(spec.get("cpu_pinning", False)),
        "sysAdminEnabled": bool(spec.get("sys_admin", False)),
        "forwards": _normalise_forwards(spec.get("forwards")),
        "template": spec.get("template") or "",
    }

    if job_type in {"pytorch", "tensorflow"}:
        task_dir = spec.get("working_dir") or default_working_dir
        raw_tasks = spec.get("tasks")
        if not raw_tasks:
            if not task_dir:
                raise CraterUsageError(
                    "working_dir is required for distributed jobs")
            if not image:
                raise CraterUsageError(
                    "image is required for distributed jobs")
            tasks = [{
                "name": "worker",
                "replicas": spec.get("replicas", 1),
                "resource": resource,
                "image": image,
                "command": spec.get("command"),
                "workingDir": task_dir,
                "ports": spec.get("ports") or [],
            }]
        else:
            tasks = []
            for item in raw_tasks:
                if not isinstance(item, dict):
                    raise CraterUsageError(f"invalid task entry: {item!r}")
                task = dict(item)
                if not task.get("resource"):
                    task["resource"] = resource
                if not task.get("image"):
                    if not image:
                        raise CraterUsageError(
                            "image is required (top-level or per task)")
                    task["image"] = image
                if not task.get("workingDir"):
                    if not task_dir:
                        raise CraterUsageError(
                            "working_dir is required for distributed job tasks")
                    task["workingDir"] = task_dir
                tasks.append(task)
        body = dict(common)
        body["tasks"] = tasks
        return f"/api/v1/vcjobs/{JOB_CREATE_PATHS[job_type]}", body

    if not image:
        raise CraterUsageError(
            "image is required (string link or {'imageLink','archs'})")
    body = dict(common)
    body["resource"] = resource
    body["image"] = image
    if job_type == "custom":
        working_dir = spec.get("working_dir") or default_working_dir
        if not working_dir:
            raise CraterUsageError("working_dir is required for custom jobs")
        body.update({
            "shell": spec.get("shell") or "/crater-start.sh",
            "command": spec.get("command") or "",
            "workingDir": working_dir,
        })
    return f"/api/v1/vcjobs/{JOB_CREATE_PATHS[job_type]}", body


class CraterClient:
    def __init__(self, base_url: Optional[str] = None, token: Optional[str] = None,
                 username: Optional[str] = None, password: Optional[str] = None,
                 auth_type: Optional[str] = None, timeout: int = DEFAULT_TIMEOUT,
                 insecure: bool = False) -> None:
        raw_url = (base_url or _env("CRATER_URL") or "").strip().rstrip("/")
        if not raw_url:
            raise CraterUsageError(
                "CRATER_URL is not set. Export the platform base URL, e.g. "
                "CRATER_URL=https://crater.example.org")
        if not raw_url.startswith(("http://", "https://")):
            raise CraterUsageError("CRATER_URL must start with http:// or https://")
        parsed = urllib.parse.urlsplit(raw_url)
        if parsed.path not in ("", "/"):
            if parsed.path.startswith("/portal"):
                # People often paste the portal URL; the API lives at the origin.
                raw_url = f"{parsed.scheme}://{parsed.netloc}"
            else:
                raise CraterUsageError(
                    "CRATER_URL must be the instance origin without a path "
                    f"(got {parsed.path!r})")
        self.base_url = raw_url
        self._token = token or _env("CRATER_TOKEN")
        self.username = username or _env("CRATER_USERNAME")
        self.password = password or _env("CRATER_PASSWORD")
        self.auth_type = (auth_type or _env("CRATER_AUTH_TYPE") or "normal").lower()
        self.timeout = timeout
        self._ssl = _ssl_context(insecure)

    # ------------------------------------------------------------------ auth
    def login(self) -> str:
        if not self.username or not self.password:
            raise CraterAuthError(
                "No Crater token available. Set CRATER_TOKEN, or provide "
                "CRATER_USERNAME and CRATER_PASSWORD for password login.")
        data = self._send("POST", "/api/auth/login", body={
            "auth": self.auth_type,
            "username": self.username,
            "password": self.password,
        }, authenticated=False)
        token = (data or {}).get("accessToken") if isinstance(data, dict) else None
        if not token:
            raise CraterAuthError("login succeeded but no accessToken was returned")
        self._token = token
        return token

    def ensure_token(self) -> str:
        if not self._token:
            self.login()
        assert self._token is not None
        return self._token

    def whoami(self) -> Dict[str, Any]:
        return self._request("GET", "/api/auth/check")

    def auth_mode(self) -> Dict[str, Any]:
        return self._send("GET", "/api/auth/mode", authenticated=False)

    # ------------------------------------------------------------------- HTTP
    def _request(self, method: str, path: str, params: Optional[Dict[str, Any]] = None,
                 body: Any = None) -> Any:
        try:
            return self._send(method, path, params=params, body=body)
        except CraterAuthError:
            if self.username and self.password:
                self.login()
                return self._send(method, path, params=params, body=body)
            raise

    def _send(self, method: str, path: str, params: Optional[Dict[str, Any]] = None,
              body: Any = None, authenticated: bool = True) -> Any:
        url = self.base_url + path
        if params:
            clean = {k: v for k, v in params.items() if v is not None}
            url += "?" + urllib.parse.urlencode(clean, doseq=True)

        headers = {"Accept": "application/json"}
        data = None
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        if authenticated:
            headers["Authorization"] = "Bearer " + self.ensure_token()

        request = urllib.request.Request(url, data=data, method=method, headers=headers)
        try:
            with urllib.request.urlopen(request, timeout=self.timeout,
                                        context=self._ssl) as response:
                raw = response.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as exc:
            raw = exc.read().decode("utf-8", "replace")
            payload = self._parse(raw)
            code = payload.get("code") if isinstance(payload, dict) else None
            message = (payload.get("msg") if isinstance(payload, dict) else None) or exc.reason
            lowered = str(message).lower()
            if exc.code == 401 or code in {40101, 40102}:
                raise CraterAuthError(str(message), code=code, status=exc.code)
            if (exc.code == 404 or code in {40401, 40402, 99999}
                    or "record not found" in lowered or "not found" in lowered):
                raise CraterNotFound(str(message), code=code, status=exc.code)
            raise CraterError(str(message), code=code, status=exc.code)
        except urllib.error.URLError as exc:
            raise CraterNetworkError(f"cannot reach {self.base_url}: {exc.reason}")
        except TimeoutError:
            raise CraterNetworkError(f"request timed out after {self.timeout}s: {path}")

        payload = self._parse(raw)
        if not isinstance(payload, dict) or "code" not in payload:
            raise CraterError(f"unexpected response from {path}", details=raw[:300])
        code = payload.get("code")
        if code != 0:
            message = payload.get("msg") or f"API error code {code}"
            if code in {40101, 40102}:
                raise CraterAuthError(message, code=code)
            raise CraterError(message, code=code)
        return payload.get("data")

    @staticmethod
    def _parse(raw: str) -> Any:
        try:
            return json.loads(raw)
        except json.JSONDecodeError:
            return None

    # ------------------------------------------------------------- job lookup
    def list_jobs(self, page: int = 1, page_size: int = 20, search: Optional[str] = None,
                  job_types: Optional[Sequence[str]] = None,
                  phases: Optional[Sequence[str]] = None,
                  statuses: Optional[Sequence[str]] = None,
                  days: Optional[int] = None, sort: Optional[str] = None,
                  all_users: bool = False) -> Dict[str, Any]:
        params: Dict[str, Any] = {
            "page": page,
            "page_size": page_size,
            "search": search,
            "days": days,
            "sort": sort,
            "job_type": list(job_types) if job_types else None,
            "status": list(statuses) if statuses else None,
            "phase": list(phases) if phases else None,
        }
        endpoint = "/api/v1/vcjobs/all" if all_users else "/api/v1/vcjobs"
        return self._request("GET", endpoint, params=params)

    def resolve_job(self, ref: str) -> str:
        """Return the cluster jobName for a display name or jobName."""
        ref = ref.strip()
        if not ref:
            raise CraterUsageError("job reference is empty")
        items = (self.list_jobs(search=ref, page_size=50, days=-1).get("items") or [])
        by_job = [item for item in items if item.get("jobName") == ref]
        if by_job:
            return by_job[0]["jobName"]
        by_name = [item for item in items if item.get("name") == ref]
        if len(by_name) == 1:
            return by_name[0]["jobName"]
        if len(by_name) > 1:
            candidates = ", ".join(item["jobName"] for item in by_name[:10])
            raise CraterUsageError(
                f"display name {ref!r} matches several jobs ({candidates}); "
                "use the cluster jobName instead")
        raise CraterNotFound(f"no job matches {ref!r}")

    def job_detail(self, job_name: str) -> Dict[str, Any]:
        return self._request("GET", f"/api/v1/vcjobs/{job_name}/detail")

    def job_pods(self, job_name: str) -> List[Dict[str, Any]]:
        return self._request("GET", f"/api/v1/vcjobs/{job_name}/pods") or []

    def job_events(self, job_name: str) -> List[Dict[str, Any]]:
        return self._request("GET", f"/api/v1/vcjobs/{job_name}/event") or []

    def job_yaml(self, job_name: str) -> str:
        return self._request("GET", f"/api/v1/vcjobs/{job_name}/yaml") or ""

    def job_template(self, job_name: str) -> Dict[str, Any]:
        raw = self._request("GET", f"/api/v1/vcjobs/{job_name}/template")
        if isinstance(raw, dict):
            return raw
        text = (raw or "").strip()
        if not text:
            raise CraterError(
                "job has no stored form template (the template annotation is empty, "
                "which is normal for jobs created directly through the API). "
                "Recreate it from a spec file, or clone it in the Crater UI.")
        try:
            parsed = json.loads(text)
        except json.JSONDecodeError as exc:
            raise CraterError(f"stored job template is not valid JSON: {exc}")
        if not isinstance(parsed, dict):
            raise CraterError("stored job template has an unexpected shape")
        return parsed

    # ---------------------------------------------------------------- create
    def create_job(self, spec: Dict[str, Any], dry_run: bool = True) -> Dict[str, Any]:
        try:
            path, body = build_create_payload(spec, default_working_dir=None)
        except CraterUsageError as exc:
            if "working_dir is required" not in str(exc):
                raise
            user_context = self.whoami()
            username = (((user_context or {}).get("user") or {}).get("name")) or "user"
            path, body = build_create_payload(spec, default_working_dir=f"/home/{username}")
        if dry_run:
            return {"dryRun": True, "endpoint": path, "body": body}

        data = self._request("POST", path, body=body)
        job_name = None
        if isinstance(data, dict):
            metadata = data.get("metadata") or {}
            job_name = metadata.get("name") or data.get("name")
        if not job_name:
            items = self.list_jobs(search=body["name"], page_size=10, days=-1).get("items") or []
            exact = [item for item in items if item.get("name") == body["name"]]
            if exact:
                job_name = exact[0].get("jobName")
        return {"name": body["name"], "jobName": job_name, "endpoint": path,
                "response": data}

    # -------------------------------------------------------------- lifecycle
    def stop_job(self, job_name: str) -> Dict[str, Any]:
        self._request("DELETE", f"/api/v1/vcjobs/{job_name}")
        status = self._wait_status(job_name, JOB_TERMINAL_STATUSES, timeout=10)
        if status not in JOB_TERMINAL_STATUSES:
            raise CraterError(
                f"stop request accepted but job {job_name} is still {status}; "
                "check `jobs get` before retrying")
        return {"jobName": job_name, "status": status}

    def delete_job(self, job_name: str, purge: bool = True) -> Dict[str, Any]:
        self._request("DELETE", f"/api/v1/vcjobs/{job_name}")
        if not purge:
            status = self._wait_status(job_name, JOB_TERMINAL_STATUSES, timeout=10)
            if status not in JOB_TERMINAL_STATUSES:
                raise CraterError(
                    f"stop request accepted but job {job_name} is still {status}; "
                    "check `jobs get` before retrying")
            try:
                self.job_detail(job_name)
                purged = False
            except CraterNotFound:
                purged = True
            return {"jobName": job_name, "purged": purged, "status": status}
        deadline = time.time() + 15
        attempts = 0
        while time.time() < deadline:
            try:
                detail = self.job_detail(job_name)
            except CraterNotFound:
                return {"jobName": job_name, "purged": True, "status": "Deleted"}
            status = (detail or {}).get("status")
            attempts += 1
            if status in JOB_TERMINAL_STATUSES:
                try:
                    self._request("DELETE", f"/api/v1/vcjobs/{job_name}")
                except CraterNotFound:
                    return {"jobName": job_name, "purged": True, "status": status}
            time.sleep(1)
        raise CraterError(
            f"delete accepted but job {job_name} is still {status} after "
            f"{attempts} attempt(s); check `jobs get` before retrying")

    def resubmit_job(self, job_name: str, new_name: Optional[str] = None,
                     dry_run: bool = True) -> Dict[str, Any]:
        template = self.job_template(job_name)
        spec = template_to_spec(template, new_name=new_name)
        return self.create_job(spec, dry_run=dry_run)

    def open_ssh(self, job_name: str) -> Dict[str, Any]:
        """Enable SSH for a running job and return its ip/port."""
        return self._request("POST", f"/api/v1/vcjobs/{job_name}/ssh")

    def snapshot_job(self, job_name: str) -> Any:
        """Save a running container as a new image (platform snapshot)."""
        return self._request("POST", f"/api/v1/vcjobs/{job_name}/snapshot")

    def _wait_status(self, job_name: str, wanted: Iterable[str], timeout: int = 10) -> Optional[str]:
        deadline = time.time() + timeout
        status = None
        while time.time() < deadline:
            try:
                status = (self.job_detail(job_name) or {}).get("status")
            except CraterNotFound:
                return "Deleted"
            if status in wanted:
                return status
            time.sleep(1)
        return status

    # ------------------------------------------------------------------ logs
    def job_logs(self, job_name: str, pod: Optional[str] = None,
                 container: Optional[str] = None, tail: int = 200,
                 previous: bool = False, timestamps: bool = False) -> Dict[str, Any]:
        pods = self.job_pods(job_name)
        if not pods:
            raise CraterError("job has no pods yet (queued, stopped, or already cleaned up)")
        pod_names = [p["name"] for p in pods]
        pod = pod or pod_names[0]
        if pod not in pod_names:
            raise CraterNotFound(f"pod {pod!r} not found; available: {', '.join(pod_names)}")

        namespace = next((p.get("namespace") for p in pods if p["name"] == pod), None)
        if not namespace:
            detail = self.job_detail(job_name)
            namespace = detail.get("namespace")
        containers = self._request(
            "GET", f"/api/v1/namespaces/{namespace}/pods/{pod}/containers") or {}
        names = [c["name"] for c in containers.get("containers", []) if not c.get("isInitContainer")]
        if not names:
            names = [c["name"] for c in containers.get("containers", [])]
        if not names:
            raise CraterError(f"pod {pod} reports no containers")
        if container and container not in names:
            raise CraterNotFound(f"container {container!r} not found; available: {', '.join(names)}")
        container = container or next((n for n in names if n in {"custom", "main", "jupyter"}),
                                      names[0])
        raw = self._request(
            "GET",
            f"/api/v1/namespaces/{namespace}/pods/{pod}/containers/{container}/log",
            params={"tailLines": tail, "timestamps": str(timestamps).lower(),
                    "follow": "false", "previous": str(previous).lower()},
        )
        text = _b64_decode(raw) if isinstance(raw, str) else json.dumps(raw)
        return {"jobName": job_name, "namespace": namespace, "pod": pod,
                "container": container, "tailLines": tail, "text": text}

    # ----------------------------------------------------------- inventory
    def quota(self) -> Dict[str, Any]:
        result: Dict[str, Any] = {}
        for key, path in (
            ("context", "/api/auth/check"),
            ("usage", "/api/v1/context/job-resource-summary?scope=personal"),
            ("quota", "/api/v1/context/quota"),
            ("accounts", "/api/v1/accounts"),
            ("gpu_resources", "/api/v1/resources?withVendorDomain=true"),
        ):
            try:
                result[key] = self._request("GET", path)
            except CraterAuthError:
                raise
            except CraterError as exc:
                result[key] = {"error": exc.message}
        return result

    def images(self, task_type: Optional[str] = None, all_images: bool = False,
               page_size: int = 50) -> Any:
        if all_images:
            return self._request("GET", "/api/v1/images/image",
                                 params={"page": 1, "page_size": page_size})
        params = {"type": task_type} if task_type else None
        data = self._request("GET", "/api/v1/images/available", params=params)
        return data.get("images", []) if isinstance(data, dict) else (data or [])

    def datasets(self) -> List[Dict[str, Any]]:
        return self._request("GET", "/api/v1/dataset/mydataset") or []

    def files(self, path: str = "") -> Any:
        suffix = ""
        if path.strip("/"):
            suffix = "/" + urllib.parse.quote(path.strip("/"), safe="/")
        return self._request("GET", f"/api/ss/files{suffix}")

    def nodes(self) -> List[Dict[str, Any]]:
        return self._request("GET", "/api/v1/nodes") or []

    def gpu_resources(self) -> Any:
        return self._request("GET", "/api/v1/resources",
                             params={"withVendorDomain": "true"})

    def resource_summary(self, scope: str = "personal") -> Dict[str, Any]:
        return self._request("GET", "/api/v1/context/job-resource-summary",
                             params={"scope": scope}) or {}

    def node_gpus(self, name: str) -> Dict[str, Any]:
        return self._request("GET", f"/api/v1/nodes/{name}/gpu")


def template_to_spec(template: Dict[str, Any], new_name: Optional[str] = None) -> Dict[str, Any]:
    """Convert a stored Crater form template into a create spec."""
    payload = template.get("data") if isinstance(template, dict) else None
    if not isinstance(payload, dict):
        raise CraterUsageError("job template is empty or malformed")
    job_type = (template.get("type") or "custom").lower()
    if job_type in {"pytorch", "tensorflow"}:
        raise CraterUsageError(
            "automatic resubmit is not implemented for multi-node "
            f"{job_type} jobs; create the replacement from a spec file")
    if new_name:
        payload["jobName"] = new_name
    task = payload.get("task") or {}
    resource = task.get("resource") or {}
    gpu = resource.get("gpu") or {}
    gpu_spec: Any = 0
    if isinstance(gpu, dict) and int(gpu.get("count") or 0) > 0:
        gpu_spec = {"count": int(gpu["count"]), "model": gpu.get("model") or "nvidia.com/gpu"}
        vgpu = resource.get("vgpu") or {}
        if isinstance(vgpu, dict) and vgpu.get("enabled") and vgpu.get("models"):
            gpu_spec["vgpu"] = {"resources": {
                m.get("label"): str(m.get("value"))
                for m in vgpu["models"] if isinstance(m, dict) and m.get("label")
            }}
        network = resource.get("network") or {}
        if (isinstance(network, dict) and network.get("enabled")
                and network.get("model")):
            gpu_spec["rdma"] = {"enabled": True,
                                "resource": network["model"], "count": 1}

    spec: Dict[str, Any] = {
        "name": new_name or payload.get("jobName"),
        "type": job_type,
        "cpu": resource.get("cpu", 1),
        "memory": resource.get("memory", 2),
        "gpu": gpu_spec,
        "image": task.get("image"),
        "command": task.get("command"),
        "shell": task.get("shell"),
        "working_dir": task.get("workingDir"),
        "env": payload.get("envs") or [],
        "mounts": payload.get("volumeMounts") or [],
        "forwards": payload.get("forwards") or [],
        "alert": bool(payload.get("alertEnabled")),
        "cpu_pinning": bool(payload.get("cpuPinningEnabled")),
        "sys_admin": bool(payload.get("sysAdminEnabled")),
        "template": json.dumps(template, ensure_ascii=False),
    }
    selector = payload.get("nodeSelector") or {}
    if selector.get("enable"):
        spec["node_selector"] = selector
    return spec


def emit(payload: Dict[str, Any]) -> None:
    print(json.dumps(payload, ensure_ascii=False))


def fail(exc: CraterError) -> int:
    sys.stderr.write(f"crater: {exc.message}\n")
    sys.stderr.write(json.dumps({"ok": False, "error": exc.to_dict()},
                                ensure_ascii=False) + "\n")
    return exc.exit_code
