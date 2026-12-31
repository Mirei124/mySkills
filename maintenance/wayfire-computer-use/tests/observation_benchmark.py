"""Benchmark CLI and stdio MCP against the same private Wayfire GTK fixture."""
import asyncio
import base64
from contextlib import asynccontextmanager
import hashlib
import json
import math
from pathlib import Path
import statistics
import subprocess
import sys
import time

from ticket_probes import act_request

WARMUP = 3
OPERATIONS = {
    "observe": {"type": "screenshot"},
    "click": {"type": "click", "button": "left", "x": 300, "y": 213},
}


def elapsed(started):
    return (time.perf_counter_ns() - started) / 1e6


def cli(binary, env, *args, body=None):
    response = subprocess.run(
        [binary, *args], env=env, input=json.dumps(body).encode() if body else None,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=40,
    )
    result = json.loads(response.stdout)
    if response.returncode:
        raise RuntimeError(result)
    return result, len(response.stdout)


@asynccontextmanager
async def mcp(binary, env):
    adapter = Path(binary).parents[2] / "mcp_server.py"
    log = Path(env["XDG_RUNTIME_DIR"]) / "benchmark-mcp.log"
    with log.open("ab") as stderr:
        process = await asyncio.create_subprocess_exec(
            sys.executable, str(adapter), "--binary", binary,
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, stderr=stderr,
            limit=32 * 1024 * 1024, env=env,
        )
    counter = 0

    async def request(method, params, notification=False):
        nonlocal counter
        message = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notification:
            counter += 1
            message["id"] = counter
        process.stdin.write(json.dumps(message).encode() + b"\n")
        await process.stdin.drain()
        if notification:
            return None
        raw = await asyncio.wait_for(process.stdout.readline(), timeout=40)
        response = json.loads(raw)
        if response.get("id") != counter or "error" in response:
            raise RuntimeError(response)
        return response["result"], len(raw)

    async def tool(name, args=None):
        result, wire_bytes = await request("tools/call", {"name": name, "arguments": args or {}})
        if result.get("isError"):
            raise RuntimeError(result["content"][0]["text"])
        return result, wire_bytes

    try:
        await request("initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "wayfire-observation-benchmark", "version": "1"},
        })
        await request("notifications/initialized", {}, notification=True)
        yield tool
    finally:
        if process.returncode is None:
            process.stdin.close()
            try:
                await asyncio.wait_for(process.wait(), timeout=5)
            except asyncio.TimeoutError:
                process.kill()
                await process.wait()


def image_call(result):
    metadata, image = result["content"]
    assert image["type"] == "image" and image["mimeType"] == "image/png"
    return json.loads(metadata["text"]), base64.b64decode(image["data"], validate=True)


def storage(frame):
    paths = list(Path(frame["screenshot_path"]).parent.glob("o-*.png"))
    return {"png_count": len(paths), "png_bytes": sum(path.stat().st_size for path in paths)}


def summarize(samples):
    data = {}
    for key in samples[0] if samples else []:
        values = sorted(sample[key] for sample in samples)
        data[key] = {"median": statistics.median(values), "p95": values[math.ceil(.95 * len(values)) - 1]}
    return data


async def sample_run(binary, env, output, caller, count):
    start_args = {"output": output, "auto_select_output": True}
    records = {operation: [] for operation in OPERATIONS}
    failures = []
    digests = set()

    async def run(frame, step):
        initial = storage(frame)
        final = frame
        for index in range(WARMUP + count):
            for operation, action in OPERATIONS.items():
                started = time.perf_counter_ns()
                try:
                    final, png, response_size, read_ms = await step(final, operation, action)
                    end_to_end = elapsed(started)
                    assert final["width"] == 1920 and final["height"] == 1080, final
                    assert png.startswith(b"\x89PNG\r\n\x1a\n")
                    if index >= WARMUP:
                        digests.add(hashlib.sha256(png).hexdigest())
                        stages = final["timing_ms"]
                        sample = {
                            "end_to_end_ms": end_to_end, "client_image_ms": read_ms,
                            "fresh_frame_ms": stages["fresh_frame"], "png_write_ms": stages["png_write"],
                            "png_bytes": len(png), "wire_response_bytes": response_size,
                        }
                        if caller == "mcp":
                            adapter_action = stages["adapter_action_cli"]
                            adapter_status = stages.get("adapter_status_cli", 0)
                            adapter_image = stages["adapter_image"]
                            sample.update(
                                adapter_action_cli_ms=adapter_action, adapter_status_cli_ms=adapter_status,
                                adapter_image_ms=adapter_image,
                                mcp_non_cli_ms=end_to_end - adapter_action - adapter_status - read_ms,
                                mcp_remainder_ms=end_to_end - adapter_action - adapter_status - adapter_image - read_ms,
                            )
                        records[operation].append(sample)
                except Exception as error:
                    failures.append({"index": index, "operation": operation, "error": str(error)})
                    # Abort this session after uncertainty and preserve the partial run.
                    return initial, storage(frame)
        return initial, storage(final)

    if caller == "cli":
        frame, _ = cli(binary, env, "start", "--output", output, "--auto-select-output")

        async def step(frame, operation, action):
            result, wire = cli(binary, env, "act", body=act_request(frame, action))
            started = time.perf_counter_ns()
            data = Path(result["screenshot_path"]).read_bytes()
            return result, data, wire, elapsed(started)

        try:
            before, after = await run(frame, step)
        finally:
            stopped, _ = cli(binary, env, "stop")
    else:
        async with mcp(binary, env) as tool:
            started, _ = await tool("wayfire_start", start_args)
            frame, _ = image_call(started)

            async def step(frame, operation, action):
                if operation == "observe":
                    result, wire = await tool("wayfire_observe")
                else:
                    result, wire = await tool("wayfire_act", {"action": action})
                started = time.perf_counter_ns()
                result, data = image_call(result)
                return result, data, wire, elapsed(started)

            try:
                before, after = await run(frame, step)
            finally:
                stopped, _ = await tool("wayfire_stop")
                stopped = stopped.get("structuredContent") or json.loads(stopped["content"][0]["text"])
    assert stopped.get("errors") == [] and storage(frame) == {"png_count": 0, "png_bytes": 0}, stopped
    return {
        "samples": records, "summary": {key: summarize(samples) for key, samples in records.items()},
        "failures": failures, "unique_pngs": len(digests), "storage_before": before, "storage_after": after,
        "storage_growth": {key: after[key] - before[key] for key in before}, "storage_after_stop": storage(frame),
    }


def benchmark(root, env, binary, output):
    count = int(env["WF_BENCHMARK"])
    report = {
        "profile": env["WF_TEST_PROFILE"], "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
        "output": output, "resolution": [1920, 1080], "portal_max_fps": 30,
        "warmup_per_operation": WARMUP, "samples_per_operation": count,
        "results": {},
    }
    stable = root / "fixture-state.stable"
    for workload in ("static", "changing"):
        if workload == "static":
            stable.touch()
        else:
            stable.unlink()
        time.sleep(.3)
        report["results"][workload] = {}
        for caller in ("cli", "mcp"):
            report["results"][workload][caller] = asyncio.run(sample_run(binary, env, output, caller, count))
            (root / "observation-benchmark.json").write_text(json.dumps(report, indent=2) + "\n")
    assert not any(run["failures"] for workload in report["results"].values() for run in workload.values()), report
