"""Unattended Windows launcher. The collector is owned and loopback-only."""

from pathlib import Path
import hashlib
import importlib.util
import json
import os
import platform
import shutil
import subprocess
import tomllib
import time
import uuid
import zipfile

ROOT = Path(__file__).resolve().parents[2]
MAIN = ROOT.parent.parent if ROOT.parent.name == ".worktrees" else ROOT
TOOLS = MAIN / ".tools" / "tracy-0.14.1"
ARCHIVE = "windows-0.14.1.zip"
DIGEST = "f7499d74914aa3ba94a2c1ce72f36477d7b61d9d0f7c9790e05274c258c97fb5"
EXES = ("tracy-capture.exe", "tracy-csvexport.exe")
MODES = ("baseline", "frame", "tracy")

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


def recipe(path):
    plan = tomllib.loads(path.read_text(encoding="utf8")) if path else {}
    unknown = plan.keys() - {"args", "assets", "inputs", "label"}
    if unknown:
        raise ValueError(f"Unknown profile fields: {sorted(unknown)}")
    if plan.get("assets", "tree") not in ("tree", "package") or not isinstance(plan.get("label", ""), str):
        raise ValueError("Expected assets = tree or package and a text label")
    for key in ("args", "inputs"):
        items = plan.get(key, [])
        if not isinstance(items, list) or not all(isinstance(s, str) and s and "\0" not in s for s in items):
            raise ValueError(f"Expected a list of non-empty strings for {key}")
    # Only game-specific switches belong here. Keep collector controls, paths,
    # backend, sampling window and CPU policy bound to the recorded command.
    reserved = {"--", "--assets", "--user", "--frames", "--frame-thread", "--render-threads", "--cpu-times",
                "--profile-warmup", "--vulkan", "--no-vsync", "--present-mode", "--max-fps", "--frame-profile", "--frame-intervals",
                "--profile-stall-at", "--memory-start"}
    if any(arg.partition("=")[0] in reserved for arg in plan.get("args", [])):
        raise ValueError("The profile recipe may not override capture controls")
    return plan


def source_file(assets, name):
    path = Path(name)
    if path.anchor or ".." in path.parts:
        raise ValueError(f"Expected a relative input within assets: {name}")
    source = (assets / path).resolve()
    if not source.is_relative_to(assets) or not source.is_file() or not source.stat().st_size:
        raise ValueError(f"Missing or invalid profile input under {assets}: {name}")
    return source


def capture_inputs(assets, plan):
    assets = assets.resolve()
    if not assets.is_dir():
        raise ValueError(f"Missing asset directory: {assets}")
    extras = {name: digest(source_file(assets, name)) for name in plan.get("inputs", [])}
    if plan.get("assets") == "package":
        source_file(assets, "package.json")
        identity = assets_hash(assets)
    else:
        identity = tree_hash(assets)
    return dict(assets=identity, input_sha256=extras, game_args=plan.get("args", []))


def tree_hash(assets):
    result = hashlib.sha256()
    for path in sorted(assets.rglob("*")):
        if path.is_symlink() or not path.resolve().is_relative_to(assets):
            raise ValueError(f"Unexpected asset link: {path}")
        if not path.is_dir():
            result.update(path.relative_to(assets).as_posix().encode() + b"\0")
            result.update(bytes.fromhex(digest(path)))
    return result.hexdigest()


def revision(cwd):
    try:
        def git(*args):
            return subprocess.check_output(["git", *args], cwd=cwd, stderr=subprocess.DEVNULL, text=True).strip()
        return git("rev-parse", "HEAD"), bool(git("status", "--porcelain"))
    except (OSError, subprocess.CalledProcessError):
        return None, None


def doctor(assets, preset=None):
    plan = recipe(preset)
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
        "assets": str(assets) if assets and assets.is_dir() else None,
        "preset": preset.stem if preset else None,
        "inputs": capture_inputs(assets, plan) if assets else None,
        "modes": list(MODES),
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


def trace(command, folder, policy, frames, timeout, cwd):
    from tracy import controller
    from tracy.zone_analysis import Workspace, _analyze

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
        cwd=str(cwd),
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
    workspace = Workspace(native)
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


def render_threads_status(cpu, requested):
    status = cpu.get("render_threads")
    if requested is None and status is None:
        return None
    if not isinstance(status, dict) or status.get("requested") != (requested or "auto"):
        raise ValueError("Missing or mismatched render thread setting. Check the game executable")
    applied = status.get("applied")
    if type(applied) is not int or applied < 1 or (
        requested not in (None, "auto") and applied > int(requested)
    ):
        raise ValueError("Inconsistent render thread count")
    return status


def launch(args):
    import frame_data

    from cpu_profile.host_policy import plan, apply

    if os.name != "nt":
        raise ValueError("Live capture requires a Windows desktop with a physical GPU")
    if not args.assets:
        raise ValueError("Specify --assets or SASHIKO_PROFILE_ASSETS (prepared game directory)")
    if not 0 <= args.warmup < args.frames <= 36000 or not 1 <= args.repeat <= 100:
        raise ValueError("Require 0 <= warmup < frames <= 36000 and 1..100 repeats")
    if not 0 < args.timeout <= 3600:
        raise ValueError("Timeout must be 1..3600 seconds")
    if args.render_threads not in (None, "auto") and (
        not args.render_threads.isascii() or not args.render_threads.isdecimal() or int(args.render_threads) < 1
    ):
        raise ValueError("--render-threads expects auto or a positive integer")
    if args.stall_at is not None and not (args.mode != "baseline" and 1 <= args.stall_at <= args.frames):
        raise ValueError("Stall must be within a profiled run")
    if args.memory and (args.warmup == 0 or args.mode == "tracy"):
        raise ValueError("Use a separate memory run with positive warmup")
    assets = args.assets.resolve()
    selected = recipe(args.recipe)
    inputs = capture_inputs(assets, selected)
    cwd = args.cwd.resolve(strict=True)
    source = args.exe.resolve(strict=True)
    if not source.is_file() or not cwd.is_dir():
        raise ValueError("Expected --exe FILE and --cwd DIRECTORY")
    folder = args.output
    if folder is None:
        if not args.issue or Path(args.issue).name != args.issue or not args.issue.startswith("sashiko-"):
            raise ValueError("Supply --issue sashiko-... or --output NEW_DIRECTORY")
        folder = (
            MAIN / "task-runs" / args.issue / (time.strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:6])
        )
    folder = folder.resolve()
    if folder.is_relative_to(assets):
        raise ValueError("Keep profiles outside the game assets")
    folder.mkdir(parents=True, exist_ok=False)
    process_policy, thread_policy = cpu_policies(args.cpu)
    policy = plan(process_policy)
    if args.mode == "tracy":
        verify_tools()
    exe = source
    if args.snapshot:
        # Keep a stable executable across repeat runs even if Cargo rebuilds the target.
        (folder / "build").mkdir()
        exe = folder / "build" / (args.mode + ".exe")
        shutil.copyfile(source, exe)
        if digest(source) != digest(exe):
            raise RuntimeError("Cargo executable changed while copying")
    commit, dirty = revision(cwd)
    meta = dict(
        schema=1,
        preset=args.preset,
        label=selected.get("label", args.preset),
        api=args.api,
        mode=args.mode,
        frames=args.frames,
        warmup=args.warmup,
        vsync=args.present_mode != "immediate",
        present_mode=args.present_mode,
        max_fps=args.max_fps,
        cpu=args.cpu,
        **inputs,
        assets_path=str(assets),
        command_binary=str(exe),
        exe_sha256=digest(exe),
        adapters=hardware(),
        commit=commit,
        dirty=dirty,
        build=args.build,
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
            *inputs["game_args"],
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
        if args.render_threads is not None:
            command += ["--render-threads", args.render_threads]
        command += ["--present-mode", args.present_mode]
        if args.max_fps is not None:
            command += ["--max-fps", str(args.max_fps)]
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
            meta["applied"] = trace(command, run, policy, args.frames, args.timeout, cwd)
        else:
            startup = subprocess.STARTUPINFO()
            startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
            startup.wShowWindow = 0
            with (run / "game.log").open("wb") as log:
                child = subprocess.Popen(
                    command,
                    cwd=cwd,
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
        meta["render_threads"] = render_threads_status(cpu, args.render_threads)
        meta["cpu_time"] = {k: v for k, v in cpu.items() if k not in ("frame_thread", "render_threads")}
        frame_data.index(run, meta)
        runs.append(frame_data.summary(run))
    return runs[0] if len(runs) == 1 else {"runs": runs}
