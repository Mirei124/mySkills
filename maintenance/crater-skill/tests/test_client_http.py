"""Offline HTTP-level test for job creation.

Starts a local stub that mimics the Crater auth and create envelopes, then verifies
the client sends the expected Bearer header and payload. No network access.

Run from the repository root:
    python3 -m unittest discover -s maintenance/crater-skill/tests -v
"""

import json
import os
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.abspath(os.path.join(HERE, "..", "..", "..", "skills", "crater-skill", "scripts"))
sys.path.insert(0, SCRIPTS)

from crater_client import CraterClient, CraterUsageError  # noqa: E402


class StubState:
    requests = []
    auth_headers = []
    user = "alice"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):  # silence test output
        pass

    def _reply(self, payload, status=200):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        StubState.requests.append(("GET", self.path, None))
        StubState.auth_headers.append(self.headers.get("Authorization"))
        if self.path == "/api/auth/check":
            self._reply({"code": 0, "data": {
                "user": {"name": StubState.user},
                "context": {"queue": "default"},
                "version": {"appVersion": "test"},
            }, "msg": ""})
        else:
            self._reply({"code": 99999, "data": None, "msg": "record not found"}, 500)

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        body = json.loads(raw) if raw else None
        StubState.requests.append(("POST", self.path, body))
        StubState.auth_headers.append(self.headers.get("Authorization"))
        if self.path in ("/api/v1/vcjobs/training", "/api/v1/vcjobs/pytorch"):
            self._reply({"code": 0, "data": {
                "metadata": {"name": "sg-alice-261202-abcd"}}, "msg": ""})
        else:
            self._reply({"code": 40400, "data": None, "msg": "not found"}, 404)


class HttpCreateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), Handler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.base = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        StubState.requests.clear()
        StubState.auth_headers.clear()

    def test_create_sends_bearer_and_payload(self):
        client = CraterClient(base_url=self.base, token="stub-token")
        result = client.create_job({
            "name": "http-test", "image": "img:1", "cpu": 2, "memory": 4,
            "command": "echo hi", "working_dir": "/home/alice",
        }, dry_run=False)
        self.assertEqual(result["jobName"], "sg-alice-261202-abcd")
        self.assertIn("Bearer stub-token", StubState.auth_headers)
        post = [r for r in StubState.requests if r[0] == "POST"][0]
        self.assertEqual(post[1], "/api/v1/vcjobs/training")
        self.assertEqual(post[2]["resource"], {"cpu": "2", "memory": "4Gi"})
        self.assertEqual(post[2]["command"], "echo hi")

    def test_missing_working_dir_uses_username(self):
        client = CraterClient(base_url=self.base, token="stub-token")
        client.create_job({"name": "home-default", "image": "img:1",
                           "command": "true"}, dry_run=False)
        post = [r for r in StubState.requests if r[0] == "POST"][0]
        self.assertEqual(post[2]["workingDir"], "/home/alice")

    def test_distributed_tasks_get_default_working_dir(self):
        client = CraterClient(base_url=self.base, token="stub-token")
        client.create_job({
            "name": "ddp", "type": "pytorch", "image": "img:1",
            "tasks": [{"name": "worker", "replicas": 2,
                       "command": "torchrun train.py"}],
        }, dry_run=False)
        post = [r for r in StubState.requests if r[0] == "POST"][0]
        task = post[2]["tasks"][0]
        self.assertEqual(task["workingDir"], "/home/alice")
        self.assertEqual(task["resource"]["cpu"], "1")
        self.assertEqual(task["image"]["imageLink"], "img:1")

    def test_invalid_gpu_fails_before_http(self):
        client = CraterClient(base_url=self.base, token="stub-token")
        with self.assertRaises(CraterUsageError):
            client.create_job({"name": "bad", "image": "img:1", "gpu": -2,
                               "working_dir": "/home/alice"}, dry_run=False)
        self.assertEqual(StubState.requests, [])


if __name__ == "__main__":
    unittest.main()
