"""Offline tests for the Crater skill's payload conversion.

Run from the repository root:
    python3 -m unittest discover -s maintenance/crater-skill/tests -v
"""

import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.abspath(os.path.join(HERE, "..", "..", "..", "skills", "crater-skill", "scripts"))
sys.path.insert(0, SCRIPTS)

from crater_client import (  # noqa: E402
    CraterUsageError,
    build_create_payload,
    template_to_spec,
)


class BuildPayloadTests(unittest.TestCase):
    def test_custom_defaults(self):
        path, body = build_create_payload(
            {"name": "smoke", "image": "img:1", "command": "echo hi"},
            default_working_dir="/home/alice",
        )
        self.assertEqual(path, "/api/v1/vcjobs/training")
        self.assertEqual(body["resource"], {"cpu": "1", "memory": "2Gi"})
        self.assertEqual(body["shell"], "/crater-start.sh")
        self.assertEqual(body["workingDir"], "/home/alice")
        self.assertEqual(body["name"], "smoke")

    def test_gpu_and_vgpu(self):
        _, body = build_create_payload({
            "name": "gpu-job",
            "image": "img:1",
            "gpu": {"count": 1, "model": "nvidia.com/gpu",
                    "vgpu": {"resources": {"nvidia.com/gpumem": "12k",
                                           "nvidia.com/gpucores": "50"}}},
            "working_dir": "/home/x",
        })
        self.assertEqual(body["resource"]["nvidia.com/gpu"], "1")
        self.assertEqual(body["resource"]["nvidia.com/gpumem"], "12k")
        self.assertEqual(body["resource"]["nvidia.com/gpucores"], "50")

    def test_mounts_and_env(self):
        _, body = build_create_payload({
            "name": "mounted",
            "image": "img:1",
            "working_dir": "/home/x",
            "env": {"A": "1", "B": 2},
            "mounts": ["user:/home/x", {"type": 2, "dataset_id": 7,
                                        "mountPath": "/data/ds"}],
        })
        self.assertEqual(body["envs"], [{"name": "A", "value": "1"},
                                        {"name": "B", "value": "2"}])
        self.assertEqual(body["volumeMounts"][0],
                         {"type": 1, "subPath": "user", "mountPath": "/home/x"})
        self.assertEqual(body["volumeMounts"][1],
                         {"type": 2, "datasetID": 7, "subPath": "",
                          "mountPath": "/data/ds"})

    def test_node_selector_exclude(self):
        _, body = build_create_payload({
            "name": "pinned", "image": "img:1", "working_dir": "/home/x",
            "node_selector": {"enable": True, "mode": "exclude", "nodes": ["n1"]},
        })
        self.assertEqual(body["selectors"],
                         [{"key": "kubernetes.io/hostname", "operator": "NotIn",
                           "values": ["n1"]}])

    def test_jupyter_has_no_command(self):
        path, body = build_create_payload(
            {"name": "nb", "image": "img:1", "type": "jupyter"})
        self.assertEqual(path, "/api/v1/vcjobs/jupyter")
        self.assertNotIn("command", body)
        self.assertNotIn("workingDir", body)

    def test_rejects_long_name(self):
        with self.assertRaises(CraterUsageError):
            build_create_payload({"name": "x" * 41, "image": "img:1",
                                  "working_dir": "/home/x"})

    def test_rejects_negative_gpu(self):
        with self.assertRaises(CraterUsageError):
            build_create_payload({"name": "neg", "image": "img:1",
                                  "gpu": -1, "working_dir": "/home/x"})

    def test_distributed_tasks_require_or_default_working_dir(self):
        base = {"name": "ddp", "type": "pytorch", "image": "img:1",
                "tasks": [{"name": "worker", "replicas": 1}]}
        with self.assertRaises(CraterUsageError):
            build_create_payload(dict(base), default_working_dir=None)
        _, body = build_create_payload(dict(base), default_working_dir="/home/alice")
        self.assertEqual(body["tasks"][0]["workingDir"], "/home/alice")

    def test_accepts_memory_suffix(self):
        _, body = build_create_payload({"name": "mem", "image": "img:1",
                                        "memory": "16Gi", "working_dir": "/"})
        self.assertEqual(body["resource"]["memory"], "16Gi")


class TemplateTests(unittest.TestCase):
    def test_custom_template_round_trip(self):
        template = {
            "version": "20261103",
            "type": "custom",
            "data": {
                "jobName": "old-name",
                "task": {
                    "resource": {"cpu": 2, "memory": 8,
                                 "gpu": {"count": 0}},
                    "image": {"imageLink": "img:1", "archs": ["linux/amd64"]},
                    "shell": "/crater-start.sh",
                    "command": "python train.py",
                    "workingDir": "/home/alice",
                },
                "volumeMounts": [{"type": 1, "subPath": "user",
                                  "mountPath": "/home/alice"}],
                "envs": [], "forwards": [],
                "alertEnabled": False, "cpuPinningEnabled": False,
                "sysAdminEnabled": False,
                "nodeSelector": {"enable": False, "mode": "include", "nodes": []},
            },
        }
        spec = template_to_spec(template, new_name="new-name")
        self.assertEqual(spec["name"], "new-name")
        self.assertEqual(spec["cpu"], 2)
        self.assertEqual(spec["memory"], 8)
        self.assertEqual(spec["command"], "python train.py")
        self.assertIn('"jobName": "new-name"', spec["template"])

        path, body = build_create_payload(spec, default_working_dir="/home/alice")
        self.assertEqual(path, "/api/v1/vcjobs/training")
        self.assertEqual(body["name"], "new-name")
        self.assertEqual(body["resource"], {"cpu": "2", "memory": "8Gi"})
        self.assertEqual(body["volumeMounts"][0]["subPath"], "user")

    def test_template_preserves_rdma(self):
        template = {
            "type": "custom",
            "data": {
                "jobName": "rdma",
                "task": {
                    "resource": {"cpu": 1, "memory": 2,
                                 "gpu": {"count": 1, "model": "nvidia.com/gpu"},
                                 "network": {"enabled": True,
                                             "model": "rdma/ib"}},
                    "image": {"imageLink": "img:1"},
                    "command": "run", "workingDir": "/home/x",
                },
                "volumeMounts": [],
            },
        }
        spec = template_to_spec(template)
        _, body = build_create_payload(spec, default_working_dir="/home/x")
        self.assertEqual(body["resource"]["nvidia.com/gpu"], "1")
        self.assertEqual(body["resource"]["rdma/ib"], "1")


class SafeQuotaTests(unittest.TestCase):
    def test_post_write_quota_failure_is_attached_not_raised(self):
        from crater import safe_quota_summary
        from crater_client import CraterAuthError

        class FailingClient:
            def quota(self):
                raise CraterAuthError("token expired")

        self.assertEqual(safe_quota_summary(FailingClient()),
                         {"error": "token expired"})


class CliParserTests(unittest.TestCase):
    def test_command_option_does_not_clobber_subcommand(self):
        from crater import build_parser

        args = build_parser().parse_args(
            ["jobs", "create", "--file", "job.json", "--command", "echo hi"])
        self.assertEqual(args.command, "jobs")
        self.assertEqual(args.job_command, "echo hi")


if __name__ == "__main__":
    unittest.main()
