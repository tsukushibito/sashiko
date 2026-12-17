"""Owned Windows capture and bounded export for Tracy clients."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import threading
import time

from cpu_profile.identity import sha256
from tracy.windows import hidden_console, owned_listener, require_nonadmin

TRACY_VERSION = "0.14.1"


def utc():
    return datetime.now(timezone.utc).isoformat()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf-8")


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def file_identity(path):
    path = Path(path).resolve()
    return {"path": str(path), "sha256": sha256(path), "size_bytes": path.stat().st_size}


def verify_file(record):
    if file_identity(record["path"]) != record:
        raise ValueError("Archived input/tool identity changed: " + record["path"])


def drain(process, path, events, prefixes):
    try:
        with Path(path).open("w", encoding="utf-8", newline="") as log:
            while line := process.stdout.readline(1024 * 1024 + 1):
                if len(line) > 1024 * 1024:
                    raise ValueError("Protocol/log line exceeds 1 MiB")
                log.write(line)
                log.flush()
                for prefix in prefixes:
                    if line.startswith(prefix + " "):
                        events.put_nowait((prefix, json.loads(line[len(prefix) + 1:])))
    except Exception as error:
        events.put_nowait(("ERROR", str(error)))
    finally:
        process.stdout.close()


def wait_event(process, events, expected, guard):
    while True:
        guard()
        try:
            kind, payload = events.get(timeout=0.05)
        except queue.Empty:
            if process.poll() is not None:
                # Drain can deliver a final line immediately after process exit.
                try:
                    kind, payload = events.get(timeout=0.2)
                except queue.Empty as error:
                    raise RuntimeError("Process exited before " + expected) from error
            else:
                continue
        if kind != expected or not isinstance(payload, dict) or payload.get("pid") != process.pid:
            raise ValueError(f"Expected owned {expected}, received {kind}: {payload}")
        return payload


def send(process, value):
    process.stdin.write(value + "\n")
    process.stdin.flush()


def stop_owned(process):
    if process is not None and process.poll() is None:
        process.kill()
        process.wait(timeout=10)


def require_available_local_port():
    # A known occupied port is refused before the target/collector is launched.
    # The target's own disconnected->connected handshake also prevents accepting
    # a trace if a different process wins the port after this observation.
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        if sys.platform == "win32":
            probe.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        probe.bind(("127.0.0.1", 8086))


def capture_window(plan, policy):
    """Use the same owned console and shutdown protocol for a WindowGame."""
    for record in (plan["binary"], *plan["tools"].values()):
        verify_file(record)
    if plan["mode"] != "connected" or plan["command"][0] != plan["binary"]["path"]:
        raise ValueError("Expected a connected frame capture of the verified executable")
    return capture_session(plan, ("SASHIKO_READY", "SASHIKO_DONE"), check_window, policy=policy)


def check_window(response, plan, *, ready):
    if response.get("capture_id") != plan["target_environment"]["SASHIKO_CAPTURE_ID"]:
        raise ValueError("Window capture nonce mismatch")


def capture_session(plan, labels, check, *, policy=None, verify_result=None):
    if sys.platform != "win32":
        raise ValueError("Capture requires Windows; analysis and planning are portable")
    for record in plan.get("controller_scripts", {}).values():
        verify_file(record)
    output = Path(plan["output"])
    output.mkdir(parents=True, exist_ok=False)
    write_json(output / "plan.json", plan)
    result = {"schema_version": 1, "status": "running", "capture_completed": False,
              "trace_content_verified": False, "plan": plan,
              "started_utc": utc(), "tokens": {}, "events": {}}
    write_json(output / "capture.json", result)
    target = broker = None
    readers = []
    started = time.monotonic()
    deadline = started + plan["timeout_seconds"]

    def guard():
        if time.monotonic() > deadline:
            raise TimeoutError("Owned Tracy run exceeded its bounded timeout")
        size = sum(path.stat().st_size for path in output.rglob("*") if path.is_file())
        if size > plan["max_output_bytes"]:
            raise ValueError("Owned Tracy output exceeded its bounded quota")

    def watch(process, name, prefixes):
        events = queue.Queue(maxsize=16)
        reader = threading.Thread(target=drain, args=(process, output / (name + ".stdout.txt"), events, prefixes), daemon=True)
        readers.append(reader)
        reader.start()
        return events

    try:
        result["tokens"]["controller"] = require_nonadmin()
        if plan["mode"] == "connected":
            result["capture_help"] = run_logged([plan["tools"]["capture"]["path"]], output, "capture-help", 15, (1,))
            help_text = (output / "capture-help.stdout.txt").read_text(encoding="utf-8", errors="replace")
            if "tracy-capture " + TRACY_VERSION not in help_text:
                raise ValueError("Capture help does not identify matched Tracy " + TRACY_VERSION)
        require_available_local_port()
        # Start no instrumented target before proving caller is non-elevated.
        with (output / "target.stderr.txt").open("wb") as stderr:
            target = subprocess.Popen(plan["command"], cwd=plan["cwd"], stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, stderr=stderr, text=True, encoding="utf-8", errors="replace",
                                      env=dict(os.environ, **plan["target_environment"]),
                                      creationflags=subprocess.CREATE_NO_WINDOW | (4 if policy is not None and policy["mode"] != "system" else 0))
            if policy is not None:
                from cpu_profile import host_policy
                result["cpu_policy"] = host_policy.apply(target.pid, policy)
            result["tokens"]["target"] = require_nonadmin(target.pid, handle=target._handle)
            target_events = watch(target, "target", labels)
            if plan["mode"] == "connected":
                ready = wait_event(target, target_events, labels[0], guard)
                check(ready, plan, ready=True)
                result["events"]["ready"] = ready
                result["listener"] = owned_listener(target.pid)
                specification = {"command": plan["capture_command"], "cwd": plan["cwd"],
                                 "stdout": str(output / "collector.stdout.txt"), "stderr": str(output / "collector.stderr.txt"),
                                 "readiness_timeout_seconds": 30,
                                 "flush_timeout_seconds": plan["flush_timeout_seconds"]}
                write_json(output / "broker-spec.json", specification)
                with (output / "broker.stderr.txt").open("wb") as broker_stderr:
                    broker = subprocess.Popen([sys.executable, str(Path(__file__).with_name("windows.py")), str(output / "broker-spec.json")],
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=broker_stderr, text=True, encoding="utf-8", **hidden_console())
                    broker_events = watch(broker, "broker", ("BROKER_READY", "BROKER_DONE"))
                    started_broker = wait_event(broker, broker_events, "BROKER_READY", guard)
                    result["tokens"].update({"capture": started_broker["capture"], "broker": started_broker["broker"]})
                    send(target, "GO")
                    done = wait_event(target, target_events, labels[1], guard)
                    check(done, plan, ready=False)
                    result["events"]["done"] = done
                    # Native normal shutdown is the actual transport barrier.
                    # Frame marks use the serial queue and can overtake pending
                    # per-thread ZoneEnd events; they do not prove a drained ROI.
                    send(target, "END")
                    result["events"]["target_end_released_utc"] = utc()
                    send(broker, "FINISH")
                    stopped = wait_event(broker, broker_events, "BROKER_DONE", guard)
                    if (stopped.get("returncode") != 0 or stopped.get("natural_client_termination") is not True
                            or stopped.get("collector_stop_requested") is not False
                            or broker.wait(timeout=10) != 0):
                        raise RuntimeError("Capture failed to complete through natural client termination")
                    broker.stdin.close()
                    broker = None
                    trace = file_identity(output / "capture.tracy")
                    if trace["size_bytes"] < 16:
                        raise ValueError("Capture did not produce a complete nonempty trace")
                    result["trace"] = trace
                    result["events"]["capture_flushed_utc"] = utc()
                    result["events"]["native_client_termination_observed"] = True
                    result["events"]["collector_stop_requested"] = False
                    result["collector_stdout_scope"] = "Rendered final snapshot of the owned hidden console after natural client shutdown and trace save. No unrelated console is read."
                    result["trace_scope"] = "Includes measured ROI plus post-ROI verification/readback and teardown. Analysis requires a complete nonce-bound measurement root and selects only its nested zones."
            while target.poll() is None:
                guard()
                time.sleep(0.05)
            if target.wait() != 0:
                raise RuntimeError("Tracy target failed; see retained logs")
            if verify_result is not None:
                verify_result(output, plan, result)
            if "panicked at" in (output / "target.stderr.txt").read_text(encoding="utf-8", errors="replace"):
                raise ValueError("Target emitted a Rust panic")
            result.update(status="passed", capture_completed=plan["mode"] == "connected")
    except BaseException as error:
        result.update(status="failed", failure=f"{type(error).__name__}: {error}")
        raise
    finally:
        cleanup_errors = []
        def clean(label, operation):
            try:
                operation()
            except Exception as error:
                cleanup_errors.append(f"{label}: {type(error).__name__}: {error}")
        if broker is not None:
            # EOF asks the broker to kill its owned capture before exiting.
            clean("close broker input", broker.stdin.close)
            try:
                broker.wait(timeout=15)
            except (OSError, subprocess.TimeoutExpired) as error:
                clean("terminate broker and its capture job", lambda: stop_owned(broker))
                if broker.poll() is None:
                    cleanup_errors.append(f"broker completion unknown: {error}")
        clean("terminate target", lambda: stop_owned(target))
        if target is not None and target.stdin:
            clean("close target input", target.stdin.close)
        for reader in readers:
            reader.join(timeout=2)
        previously_passed = result["status"] == "passed"
        if cleanup_errors:
            result.update(status="failed", capture_completed=False, cleanup_errors=cleanup_errors)
        result["finished_utc"] = utc()
        result["controller_wall_seconds"] = time.monotonic() - started
        write_json(output / "capture.json", result)
        if cleanup_errors and previously_passed:
            raise RuntimeError("Owned process cleanup failed; see retained capture.json")
    return result


def run_logged(command, output, name, timeout, expected_codes=(0,), *, stage=None,
               max_output_bytes=2 * 1024 * 1024 * 1024):
    stdout, stderr = output / (name + ".stdout.txt"), output / (name + ".stderr.txt")
    with stdout.open("wb") as out, stderr.open("wb") as err:
        process = subprocess.Popen(command, stdout=out, stderr=err, **hidden_console())
        try:
            evidence = require_nonadmin(process.pid, handle=process._handle)
            if stage is not None:
                stage.update(token=evidence, pid=process.pid)
            deadline = time.monotonic() + timeout
            while process.poll() is None:
                if time.monotonic() > deadline:
                    raise subprocess.TimeoutExpired(command, timeout)
                if stdout.stat().st_size + stderr.stat().st_size > max_output_bytes:
                    raise ValueError("Native export/help output exceeded the per-stage polling quota")
                try:
                    process.wait(timeout=0.05)
                except subprocess.TimeoutExpired:
                    pass
            code = process.wait()
            if stdout.stat().st_size + stderr.stat().st_size > max_output_bytes:
                raise ValueError("Native export/help output exceeded the per-stage polling quota")
        finally:
            stop_owned(process)
    if code not in expected_codes:
        raise RuntimeError(f"Tool {name} exited {code}; see logs")
    return {"command": command, "returncode": code, "token": evidence,
            "stdout": file_identity(stdout), "stderr": file_identity(stderr)}


def export_stage(result, command, output, name, timeout, max_output_bytes=2 * 1024 * 1024 * 1024):
    stage = {"command": command, "status": "running", "started_utc": utc(), "max_output_bytes": max_output_bytes}
    result["stages"][name] = stage
    try:
        stage.update(run_logged(command, output, name, timeout, stage=stage,
                                max_output_bytes=max_output_bytes), status="passed")
    except BaseException as error:
        stage.update(status="failed", error=f"{type(error).__name__}: {error}")
        for role in ("stdout", "stderr"):
            path = output / (name + "." + role + ".txt")
            if path.exists():
                stage[role] = file_identity(path)
        raise
    finally:
        stage["finished_utc"] = utc()
