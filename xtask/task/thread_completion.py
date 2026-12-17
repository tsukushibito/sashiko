"""Run a sashiko job and notify its originating Codex thread on process exit."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from urllib.parse import urlsplit
from uuid import UUID

import psutil


ROOT = Path(__file__).resolve().parents[2]
TASKS = ROOT / "build" / "tasks"


def save(path, record):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    temporary.replace(path)


def read(path):
    return json.loads(path.read_bytes())


def job_dir(value):
    path = Path(value).resolve()
    if not path.is_relative_to(TASKS) or len(path.relative_to(TASKS).parts) < 2:
        raise ValueError("Choose a run directory under build/tasks/<beads-id>/")
    return path


def local_endpoint(address):
    if address.startswith("unix://"):
        return address
    url = urlsplit(address)
    if url.scheme in {"ws", "wss"} and url.hostname in {"localhost", "127.0.0.1", "::1"}:
        if not url.username and not url.password and not url.query and not url.fragment:
            return address
    raise ValueError("Expected a local Codex App Server endpoint")


def owner_route():
    for parent in psutil.Process().parents():
        try:
            if parent.name().lower() not in {"codex", "codex.exe"}:
                continue
            args = parent.cmdline()[1:]
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
        if not args or args[0] != "app-server":
            continue
        for i, arg in enumerate(args):
            if arg == "--listen":
                address = args[i + 1]
                break
            if arg.startswith("--listen="):
                address = arg.partition("=")[2]
                break
        else:
            address = "stdio://"
        if address == "stdio://":
            # The loaded private owner consumes the shared, per-thread queue.
            return "unix://", False
        return local_endpoint(address), True
    raise ValueError("Cannot identify the owner. Specify --server or --shared-inbox.")


def run_job(args):
    thread = str(UUID(os.environ["CODEX_THREAD_ID"]))
    if args.server:
        endpoint, resume = local_endpoint(args.server), True
    elif args.shared_inbox:
        endpoint, resume = "unix://", False
    else:
        endpoint, resume = owner_route()
    command = args.command
    if not command:
        raise ValueError("Supply the job executable and arguments after --")
    folder = job_dir(args.directory)
    folder.mkdir(parents=True, exist_ok=False)
    runner = psutil.Process()
    save(folder / "job.json", {
        "thread": thread, "endpoint": endpoint, "resume": resume,
        "pid": runner.pid, "created": runner.create_time(),
    })
    print(f"Job {folder.relative_to(ROOT)} for {thread} via {endpoint} (resume={resume})", flush=True)
    with (folder / "job.log").open("wb") as log:
        try:
            code = subprocess.run(
                command, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
            ).returncode
        except OSError as exc:
            log.write(str(exc).encode("utf-8", errors="replace"))
            code = 1
    save(folder / "result.json", {"exit_code": code})
    return code


def codex_command():
    if os.name != "nt":
        return shutil.which("codex") or "codex"
    native = shutil.which("codex.exe")
    if native:
        return native
    home = Path(os.environ.get("CODEX_HOME") or Path.home() / ".codex")
    managed = home / "packages/app-server-daemon/current/bin/codex.exe"
    if managed.is_file():
        return str(managed)
    raise ValueError("A native codex.exe from Codex CLI or its managed daemon is required")


def notify(args):
    folder = job_dir(args.directory)
    job = read(folder / "job.json")
    thread = str(UUID(args.thread))
    if thread != job["thread"]:
        raise ValueError("Thread does not match the originating job")
    endpoint = local_endpoint(job["endpoint"])
    cli = codex_command()
    result = folder / "result.json"
    attempt = folder / "notification"
    if attempt.exists():
        raise ValueError(f"Notification was already attempted; see {attempt}")
    if endpoint == "unix://":
        try:
            probe = subprocess.run(
                [cli, "app-server", "daemon", "version"], stdin=subprocess.DEVNULL,
                capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=10,
            )
        except subprocess.TimeoutExpired as exc:
            raise ValueError("Timed out connecting to the local Codex daemon") from exc
        if probe.returncode or json.loads(probe.stdout).get("status") != "running":
            raise ValueError(f"Local Codex daemon unavailable: {probe.stderr or probe.stdout}")
    if not result.exists():
        try:
            runner = psutil.Process(job["pid"])
            if runner.create_time() == job["created"]:
                print(f"Waiting for sashiko job PID {runner.pid}", flush=True)
                runner.wait()
        except psutil.NoSuchProcess:
            pass
    outcome = f"exit code {int(read(result)['exit_code'])}" if result.exists() else "runner stopped without a result"
    relative = folder.relative_to(ROOT).as_posix()
    message = f"Sashiko job {relative}: {outcome}. Check the result and report back within the original task."
    command = [cli, "queue", "--remote", endpoint, "--thread", thread, "--message", message]
    if job["resume"]:
        command.append("--resume")
    # An interrupted or ambiguous send must never automatically enqueue twice.
    attempt.mkdir()
    try:
        sent = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, encoding="utf-8", errors="replace", timeout=45)
        detail = (sent.stdout + sent.stderr).strip()
        if sent.returncode:
            state = "unconfirmed"
        elif "warning:" in sent.stderr.lower():
            state = "queued_with_warning"
        else:
            state = "queued"
    except (OSError, subprocess.TimeoutExpired) as exc:
        state, detail = "unconfirmed", str(exc)
    save(attempt / "receipt.json", dict(state=state, detail=detail))
    print(f"{state}: {detail}", flush=True)
    return 0 if state == "queued" else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    run = actions.add_parser("run")
    route = run.add_mutually_exclusive_group()
    route.add_argument("--server", help="Known local endpoint of the owning server")
    route.add_argument("--shared-inbox", action="store_true", help="Queue for a loaded private owner")
    run.add_argument("directory")
    run.add_argument("command", nargs=argparse.REMAINDER)
    send = actions.add_parser("notify")
    send.add_argument("--thread", required=True, help="Originating thread UUID from the launch")
    send.add_argument("directory")
    args = parser.parse_args()
    try:
        return run_job(args) if args.action == "run" else notify(args)
    except (KeyError, ValueError, OSError, psutil.Error) as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    sys.exit(main())
