"""Unattended Windows launcher. The collector is owned and loopback-only."""

from pathlib import Path
import hashlib
import importlib.util
import json
import os
import platform
import shutil
import subprocess
import sys
import time
import uuid
import zipfile

ROOT = Path(__file__).resolve().parents[2]
MAIN = ROOT.parent.parent if ROOT.parent.name == ".worktrees" else ROOT
TOOLS = MAIN / ".tools" / "tracy-0.14.1"
ARCHIVE = "windows-0.14.1.zip"
DIGEST = "f7499d74914aa3ba94a2c1ce72f36477d7b61d9d0f7c9790e05274c258c97fb5"
EXES = ("tracy-capture.exe", "tracy-csvexport.exe")
FEATURE = {"baseline": "capture", "frame": "capture,frame-profiling", "tracy": "capture,frame-profiling,tracy"}


sys.path.insert(0, str(ROOT / "tools"))
from cpu_profile.identity import sha256 as digest


def verify_tools():
    if digest(TOOLS / ARCHIVE) != DIGEST:
        raise ValueError("Tracy 0.14.1 ZIP hash mismatch")
    with zipfile.ZipFile(TOOLS / ARCHIVE) as bundle:
        for name in EXES:
            if digest(TOOLS / "bin" / name) != hashlib.sha256(bundle.read(name)).hexdigest():
                raise ValueError("Tracy tool differs from verified archive: " + name)


def setup():
    from urllib.request import urlopen

    TOOLS.mkdir(parents=True, exist_ok=True)
    archive = TOOLS / ARCHIVE
    if not archive.exists():
        url = "https://github.com/wolfpld/tracy/releases/download/v0.14.1/" + ARCHIVE
        with urlopen(url, timeout=90) as stream:
            data = stream.read(128 << 20)
        if hashlib.sha256(data).hexdigest() != DIGEST:
            raise ValueError("Unexpected Tracy release")
        with archive.open("xb") as output:
            output.write(data)
    if digest(archive) != DIGEST:
        raise ValueError("Unrecognized archive")
    (TOOLS / "bin").mkdir(exist_ok=True)
    with zipfile.ZipFile(archive) as bundle:
        for name in EXES:
            target = TOOLS / "bin" / name
            if not target.exists():
                with target.open("xb") as output:
                    output.write(bundle.read(name))
    verify_tools()
    return {"tracy": "0.14.1", "location": str(TOOLS)}


def hardware():
    if os.name != "nt":
        return []
    try:
        data = subprocess.check_output(
            [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion | ConvertTo-Json -Compress",
            ],
            timeout=12,
            creationflags=subprocess.CREATE_NO_WINDOW,
            stderr=subprocess.DEVNULL,
        )
        return json.loads(data)
    except (OSError, ValueError, subprocess.SubprocessError):
        return []


def forest_hash(assets):
    # This fixture is generated separately and is not shipped with the game.
    if not assets:
        return None
    path = assets / "forest-trial.sfr"
    if not path.is_file() or not path.stat().st_size or not path.resolve().is_relative_to(assets.resolve()):
        return None
    return digest(path)


def capture_inputs(assets, preset):
    if not (assets / "package.json").is_file():
        raise ValueError("Missing game/package.json. Run tools/echoes/prepare.py first")
    trial = None
    if preset == "forest-flight":
        trial = forest_hash(assets)
        if not trial:
            raise ValueError(
                "Missing forest-trial.sfr. Run cargo run --locked --release -p echoes-of-the-valley "
                f'--features review-cli --bin valley-forest -- "{assets}"'
            )
    return dict(assets=assets_hash(assets), forest_trial_sha256=trial)


def doctor(assets):
    try:
        verify_tools()
        tracy = "verified 0.14.1"
    except (OSError, ValueError, KeyError, zipfile.BadZipFile) as exc:
        tracy = str(exc)
    return {
        "windows": os.name == "nt",
        "python": platform.python_version(),
        "cargo": shutil.which("cargo"),
        "png": importlib.util.find_spec("PIL") is not None,
        "adapters": hardware(),
        "tracy": tracy,
        "assets": str(assets) if assets and (assets / "package.json").is_file() else None,
        "forest_trial_sha256": forest_hash(assets),
        "presets": ["valley-tour", "forest-flight"],
        "modes": list(FEATURE),
        "calibration": "probed on the selected runtime during run",
        "admin_required": False,
    }


def assets_hash(folder):
    package = folder / "package.json"
    identity = hashlib.sha256(package.read_bytes())
    for item in sorted(json.loads(package.read_bytes())["files"]):
        matches = sorted(folder.glob(item)) if "*" in item else [folder / item]
        if not matches:
            raise ValueError(f"No package matches for {item}")
        for candidate in matches:
            source = candidate.resolve()
            if not source.is_relative_to(folder):
                raise ValueError("Package input outside asset directory")
            identity.update(source.relative_to(folder).as_posix().encode())
            identity.update(bytes.fromhex(digest(source)))
    return identity.hexdigest()


def build(mode, target, memory):
    target.mkdir(parents=True, exist_ok=True)
    cmd = [
        "cargo",
        "build",
        "--locked",
        "--release",
        "-p",
        "echoes-of-the-valley",
        "--bin",
        "echoes-of-the-valley",
        "--features",
        FEATURE[mode] + (",memory-profiling" if memory else ""),
        "--message-format=json",
    ]
    result = subprocess.run(cmd, stdout=subprocess.PIPE, cwd=ROOT, check=True)
    paths = [
        item["executable"]
        for item in map(json.loads, result.stdout.splitlines())
        if item.get("executable") and item["target"]["name"] == "echoes-of-the-valley"
    ]
    (source,) = paths
    exe = target / (mode + ".exe")
    shutil.copyfile(source, exe)
    if digest(source) != digest(exe):
        raise RuntimeError("Cargo executable changed while copying")
    return exe


def trace(command, folder, policy, frames, timeout):
    sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tools/tracy")]
    from tracy import profile as controller
    from zone_analysis import Workspace, _analyze

    verify_tools()
    native = folder / "native"
    nonce = uuid.uuid4().hex
    capture, export = [str(TOOLS / "bin" / name) for name in EXES]
    plan = dict(
        command=command,
        binary=controller.file_identity(command[0]),
        tools={
            "capture": controller.file_identity(capture),
            "csvexport": controller.file_identity(export),
        },
        cwd=str(ROOT),
        output=str(native),
        mode="connected",
        timeout_seconds=timeout,
        flush_timeout_seconds=120,
        max_output_bytes=2048 << 20,
        capture_command=[capture, "-a", "127.0.0.1", "-p", "8086", "-o", str(native / "capture.tracy")],
        target_environment={"SASHIKO_CAPTURE_ID": nonce, "TRACY_PORT": "8086", "TRACY_NO_EXIT": "0"},
    )
    result = controller.capture_window(plan, policy)
    controller.verify_file(result["trace"])
    controller.verify_file(plan["tools"]["csvexport"])
    evidence = {"stages": {}}
    controller.export_stage(evidence, [export, "--help"], native, "help", 15)
    help_text = "".join(
        (native / ("help." + stream + ".txt")).read_text(errors="replace")
        for stream in ("stdout", "stderr")
    )
    if "tracy-csvexport 0.14.1" not in help_text or "--self" not in help_text:
        raise ValueError("Unrecognized Tracy exporter")
    for name, flags in (("inclusive", []), ("self", ["-e"])):
        controller.export_stage(
            evidence, [export, "-u", "-s", "\t", *flags, result["trace"]["path"]], native, name, timeout
        )
    controller.write_json(native / "export.json", evidence)
    workspace = Workspace(native, prefix="sashiko")
    try:
        report = _analyze(
            workspace, native / "inclusive.stdout.txt", native / "self.stdout.txt", frames, nonce
        )
        workspace.db.execute("CREATE INDEX by_frame ON costs(frame_id,self_ns DESC)")
        workspace.db.execute("CREATE INDEX by_start ON zones(start) WHERE in_roi=1")
        workspace.db.commit()
        report["semantics"] = (
            "Elapsed zones including waits. Frame starts before update and ends at presentation."
        )
        controller.write_json(native / "zones.json", report)
    finally:
        workspace.close()
    return result["cpu_policy"]


def cpu_policies(cpu):
    """Keep the process-wide benchmark control separate from game thread settings."""
    return ("performance-cores", "system") if cpu == "performance-cores" else ("system", cpu)


def frame_thread_status(cpu, requested):
    status = cpu.get("frame_thread")
    if not isinstance(status, dict) or status.get("requested") != requested:
        raise ValueError("Missing or mismatched frame thread setting. Check the game executable")
    active = status.get("applied")
    if active not in ("system", requested) or bool(status.get("fallback")) != (active != requested):
        raise ValueError("Inconsistent frame thread setting")
    if (active == "cpu-sets") != bool(status.get("cores")):
        raise ValueError("Inconsistent frame thread CPU Sets")
    return status


def launch(args):
    import frame_data

    sys.path.insert(0, str(ROOT / "tools/bistro"))
    from host_policy import plan, apply

    if os.name != "nt":
        raise ValueError("Live capture requires a Windows desktop with a physical GPU")
    if not args.assets:
        raise ValueError("Specify --assets or SASHIKO_VALLEY_ASSETS (prepared game directory)")
    if not 0 <= args.warmup < args.frames <= 36000 or not 1 <= args.repeat <= 100:
        raise ValueError("Require 0 <= warmup < frames <= 36000 and 1..100 repeats")
    if not 0 < args.timeout <= 3600:
        raise ValueError("Timeout must be 1..3600 seconds")
    if args.stall_at is not None and not (args.mode != "baseline" and 1 <= args.stall_at <= args.frames):
        raise ValueError("Stall must be within a profiled run")
    if args.memory and (args.warmup == 0 or args.mode == "tracy"):
        raise ValueError("Use a separate memory run with positive warmup")
    assets = args.assets.resolve()
    inputs = capture_inputs(assets, args.preset)
    folder = args.output
    if folder is None:
        if not args.issue or Path(args.issue).name != args.issue or not args.issue.startswith("sashiko-"):
            raise ValueError("Supply --issue sashiko-... or --output NEW_DIRECTORY")
        folder = (
            MAIN / "task-runs" / args.issue / (time.strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:6])
        )
    folder = folder.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    process_policy, thread_policy = cpu_policies(args.cpu)
    policy = plan(process_policy)
    if args.mode == "tracy":
        verify_tools()
    exe = args.exe.resolve() if args.exe else build(args.mode, folder / "build", args.memory)
    git = lambda *cmd: subprocess.check_output(["git", *cmd], cwd=ROOT, text=True).strip()
    meta = dict(
        schema=1,
        preset=args.preset,
        api=args.api,
        mode=args.mode,
        frames=args.frames,
        warmup=args.warmup,
        vsync=not args.no_vsync,
        cpu=args.cpu,
        **inputs,
        assets_path=str(assets),
        command_binary=str(exe),
        exe_sha256=digest(exe),
        adapters=hardware(),
        commit=git("rev-parse", "HEAD"),
        dirty=bool(git("status", "--porcelain")),
        build="provided" if args.exe else FEATURE[args.mode],
        stall_at=args.stall_at,
        memory=args.memory,
        os=platform.platform(),
    )
    runs = []
    for i in range(args.repeat):
        run = folder if args.repeat == 1 else folder / f"run-{i+1:02d}"
        if run != folder:
            run.mkdir()
        command = [
            str(exe),
            "--assets",
            str(assets),
            "--user",
            str(run / "player"),
            "--tour",
            "--stride",
            "1",
            "--mute",
            "--frames",
            str(args.frames),
            "--frame-thread",
            thread_policy,
            "--cpu-times",
            str(run / "cpu.json"),
            "--profile-warmup",
            str(args.warmup),
        ]
        if args.api == "vulkan":
            command.append("--vulkan")
        if args.preset == "forest-flight":
            command += ["--world", "forest"]
        if args.no_vsync:
            command.append("--no-vsync")
        if args.mode != "baseline":
            command += ["--frame-profile", str(run / "frames.ndjson")]
        else:
            command += ["--frame-intervals", str(run / "intervals.json")]
        if args.stall_at:
            command += ["--profile-stall-at", str(args.stall_at)]
        if args.memory:
            command += ["--memory-start", str(args.warmup)]
        meta["command"] = command
        if digest(exe) != meta["exe_sha256"]:
            raise ValueError("Executable changed between runs")
        if args.mode == "tracy":
            meta["applied"] = trace(command, run, policy, args.frames, args.timeout)
        else:
            startup = subprocess.STARTUPINFO()
            startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
            startup.wShowWindow = 0
            with (run / "game.log").open("wb") as log:
                child = subprocess.Popen(
                    command,
                    cwd=ROOT,
                    stdout=log,
                    stderr=subprocess.STDOUT,
                    startupinfo=startup,
                    creationflags=subprocess.CREATE_NO_WINDOW | (4 if process_policy != "system" else 0),
                )
                try:
                    meta["applied"] = apply(child.pid, policy)
                    if child.wait(timeout=args.timeout):
                        raise RuntimeError(f"Game failed. See {run / 'game.log'}")
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait()
        cpu = frame_data.read(run, "cpu.json")
        if cpu["frames"] != args.frames - args.warmup:
            raise ValueError("CPU observation count mismatch")
        if args.memory:
            lines = (run / "game.log").read_text(encoding="utf8", errors="replace").splitlines()
            prefix = f"frame {args.warmup}..last presentation "
            snapshots = [line.removeprefix(prefix) for line in lines if line.startswith(prefix)]
            if len(snapshots) != 1:
                raise ValueError("Missing steady memory counters. Check memory-profiling feature")
            meta["memory_snapshot"] = snapshots[0]
        meta["frame_thread"] = frame_thread_status(cpu, thread_policy)
        meta["cpu_time"] = {k: v for k, v in cpu.items() if k != "frame_thread"}
        frame_data.index(run, meta)
        runs.append(frame_data.summary(run))
    return runs[0] if len(runs) == 1 else {"runs": runs}
