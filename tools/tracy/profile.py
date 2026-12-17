"""Legacy Bistro only. For WindowGame sessions use tools/diagnostics/frames.py.

Use matched portable Tracy 0.14.1 binaries. READY follows warmup; the private
capture connects to localhost, then GO permits the target to verify connection
and begin its ROI. DONE precedes END, post-ROI readback and normal target return.
The native client destructor drains its queues before the collector saves and
exits naturally. Disconnected mode measures the same instrumented bytes
without a collector. No command changes UAC, ETW, kernel or machine settings.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "tools/bistro"))
from cpu_profile.identity import sha256, verify_manifest
from measure_runtime import is_bistro_build, validate_report
from tracy.controller import (
    TRACY_VERSION, capture_session, export_stage, file_identity, load, utc, verify_file, write_json,
)
from tracy.windows import require_nonadmin
from tracy.zone_analysis import analyze_zones

TRACY_FEATURES = {"enable", "ondemand", "only-localhost"}
DIAGNOSTICS = {"development-validation", "vulkan-diagnostics", "d3d12-diagnostics", "graph-diagnostics", "memory-profiling"}


def check_tool_provenance(path, tools):
    provenance = load(path)
    if provenance.get("tracy_version") != TRACY_VERSION or provenance.get("token_elevation") != 0:
        raise ValueError("Tool provenance must identify matched non-admin Tracy " + TRACY_VERSION)
    for role in ("capture", "csvexport"):
        recorded = provenance.get("tools", {}).get("tracy-" + role, {})
        if (recorded.get("sha256") != tools[role]["sha256"]
                or Path(recorded.get("path", "")).resolve() != Path(tools[role]["path"])):
            raise ValueError("Tool executable differs from archived bundle provenance")
    archive = provenance.get("archive", {})
    if not archive.get("path") or sha256(archive["path"]) != archive.get("sha256"):
        raise ValueError("Portable archive bytes differ from bundle provenance")
    return file_identity(archive["path"])


def check_instrumented(manifest):
    build = manifest["build"]
    if build.get("bin") == "scene-viewer":
        raise ValueError("scene-viewer does not support the legacy Bistro Tracy handshake")
    features = set(build.get("effective_features", []))
    if (build.get("instrumentation") != "tracy" or build.get("artifact_class") != "tracy-instrumented"
            or "tracy" not in features or not is_bistro_build(build)):
        raise ValueError("Tracy requires an explicitly archived instrumented Bistro build")
    if build.get("profile") not in ("release", "profiling") or features & DIAGNOSTICS:
        raise ValueError("Tracy requires release-derived optimization without validation diagnostics")
    if not {"vulkan", "d3d12"}.issubset(features):
        raise ValueError("Use one instrumented artifact containing both APIs")
    dependencies = build.get("instrumentation_dependencies", [])
    if {item["target"] for item in dependencies} != {"tracy_client", "tracy_client_sys"}:
        raise ValueError("Missing actual Tracy dependency feature proof")
    for item in dependencies:
        if set(item.get("features", [])) != TRACY_FEATURES:
            raise ValueError("Tracy dependency enables unsupported collection features")
        version = "0.19.0" if item["target"] == "tracy_client" else "0.30.1"
        if not item.get("package_id", "").endswith("@" + version):
            raise ValueError("Tracy dependency version differs from the matched 0.14.1 tool contract")
    source = manifest.get("git", {})
    if (source.get("dirty_status") != "" or not re.fullmatch(r"[a-f0-9]{40}", source.get("commit", ""))
            or not source.get("source_hashes")):
        raise ValueError("Tracy measurements require committed, identified build sources")


def make_plan(args):
    for name in ("frames", "warmup", "width", "height", "inflight"):
        value = getattr(args, name)
        if type(value) is not int or value <= 0:
            raise ValueError(name + " must be a positive integer")
    if not 0 < args.timeout_seconds <= 3600 or not 0 < args.flush_timeout_seconds <= 120:
        raise ValueError("Timeout must be (0,3600]; flush timeout (0,120]")
    if not 16 <= args.max_output_mib <= 65536:
        raise ValueError("max-output-mib must be [16,65536]")
    manifest_path = Path(args.build_manifest).resolve()
    manifest = verify_manifest(manifest_path)
    check_instrumented(manifest)
    output = Path(args.output).resolve()
    if output.exists():
        raise ValueError("Output must be a new directory; existing artifacts are never overwritten")
    binary = (manifest_path.parent / manifest["binary"]["path"]).resolve()
    command = [str(binary), "--api", args.api, "--view", args.view, "--width", str(args.width),
               "--height", str(args.height), "--frames", str(args.frames), "--warmup", str(args.warmup),
               "--inflight", str(args.inflight), "--output", str(output / "target")]
    inputs = {"conditions": file_identity(ROOT / "examples/renderer-scenes/assets/bistro/conditions.json")}
    if args.fixture:
        command += ["--fixture"]
    else:
        inputs["cook_manifest"] = file_identity(args.manifest)
        command += ["--manifest", inputs["cook_manifest"]["path"]]
    tools = {}
    if args.mode == "connected":
        if not args.capture_exe or not args.csvexport_exe:
            raise ValueError("Connected capture requires explicit matched capture and csvexport executables")
        tools = {"capture": file_identity(args.capture_exe), "csvexport": file_identity(args.csvexport_exe)}
        command += ["--capture-handshake"]
    if args.tool_provenance:
        inputs["tool_provenance"] = file_identity(args.tool_provenance)
        if tools:
            inputs["tool_archive"] = check_tool_provenance(args.tool_provenance, tools)
    return {"schema_version": 1, "created_utc": utc(), "mode": args.mode, "api": args.api,
            "output": str(output), "cwd": str(Path(args.cwd).resolve()),
            "build_manifest": file_identity(manifest_path), "binary": manifest["binary"], "pdb": manifest["pdb"],
            "source": manifest["git"], "build": manifest["build"], "inputs": inputs, "tools": tools,
            "tracy_version": TRACY_VERSION, "command": command, "frames": args.frames,
            "warmup": args.warmup, "width": args.width, "height": args.height, "inflight": args.inflight,
            "fixture": args.fixture, "view": "fixture" if args.fixture else args.view,
            "timeout_seconds": args.timeout_seconds, "flush_timeout_seconds": args.flush_timeout_seconds,
            "max_output_bytes": args.max_output_mib * 1024 * 1024,
            "quota_scope": "Polling guard over owned output files; collector in-memory buffers and a single native write may transiently exceed the file quota. No preexisting outputs are reused.",
            "capture_command": ([tools["capture"]["path"], "-a", "127.0.0.1", "-p", "8086", "-o", str(output / "capture.tracy")] if tools else None),
            "target_environment": {"TRACY_PORT": "8086", "TRACY_NO_EXIT": "0", "RENDERER_TRACY_CAPTURE_ID": uuid.uuid4().hex},
            "controller_scripts": {"planner": file_identity(__file__), "controller": file_identity(Path(__file__).with_name("controller.py")), "broker": file_identity(Path(__file__).with_name("windows.py"))},
            "completion_protocol": "DONE -> END -> normal target return -> native client queue drain/Terminate -> collector natural exit/save; no normal-path SIGINT or Disconnect",
            "contract": "Instrumented elapsed wall zones only; not normal-release results, CPU samples or scheduler attribution. Serial owned process, localhost only, hidden private capture console, verified non-elevated tokens, no system settings changes. Raw trace includes post-ROI readback/teardown; analysis selects the closed measurement root."}


def verify_plan(plan):
    verify_file(plan["build_manifest"])
    manifest = verify_manifest(plan["build_manifest"]["path"])
    check_instrumented(manifest)
    if manifest["binary"] != plan["binary"] or manifest["pdb"] != plan["pdb"]:
        raise ValueError("Build identity differs from plan")
    for record in [*plan["inputs"].values(), *plan["tools"].values()]:
        verify_file(record)


def checked_handshake(payload, plan, *, ready):
    if payload.get("api") != plan["api"] or payload.get("measured_frames") != plan["frames"]:
        raise ValueError("Handshake workload/ROI differs from plan")
    if payload.get("tracy_connected") is not (not ready):
        raise ValueError("Unexpected Tracy connection at handshake boundary")
    if payload.get("capture_id") != plan["target_environment"]["RENDERER_TRACY_CAPTURE_ID"]:
        raise ValueError("Handshake does not identify the exact planned run")
    if ready:
        if payload.get("warmup_done") is not True or payload.get("warmup_frames") != plan["warmup"]:
            raise ValueError("Target did not establish requested warmup")
        if payload.get("conditions_sha256") != plan["inputs"]["conditions"]["sha256"]:
            raise ValueError("Target embedded conditions differ from the planned source")
        if not plan["fixture"] and payload.get("cook_manifest_sha256") != plan["inputs"]["cook_manifest"]["sha256"]:
            raise ValueError("Target cook input differs from plan")


def capture(plan):
    verify_plan(plan)
    return capture_session(plan, ("BISTRO_READY", "BISTRO_DONE"), checked_handshake,
                           verify_result=verify_bistro_result)


def verify_bistro_result(output, plan, result):
    report_path = output / "target/report.json"
    report = load(report_path)
    expected_connected = plan["mode"] == "connected"
    tracing = report.get("tracy", {})
    if (tracing.get("enabled") is not True
            or tracing.get("connected_at_measurement_start") is not expected_connected
            or tracing.get("connected_at_measurement_end") is not expected_connected
            or tracing.get("capture_handshake") is not expected_connected
            or tracing.get("capture_id") != plan["target_environment"]["RENDERER_TRACY_CAPTURE_ID"]):
        raise ValueError("Target Tracy connection boundaries differ from requested mode")
    result["tracy"] = tracing
    result["connection_observation_scope"] = "Target observed connection state at ROI start/end; disconnected mode launches no collector. No per-frame connection polling, so boundary observations do not prove absence of an unrelated transient collector during the ROI."
    result["runner_metrics"] = validate_report(report, {"api": plan["api"], "gpu_timing": "off"}, plan)
    result["report"] = file_identity(report_path)
    result["identity"] = report["identity"]
    if plan["mode"] == "connected" and result["events"]["done"]["measurement"] != report["measurement"]:
        raise ValueError("DONE measurement changed during post-ROI output")


def export(args):
    if sys.platform != "win32":
        raise ValueError("Portable Windows export requires Windows")
    if not 0 < args.timeout_seconds <= 3600:
        raise ValueError("Export timeout must be (0,3600]")
    max_output_mib = getattr(args, "max_output_mib", 2048)
    if not 16 <= max_output_mib <= 65536:
        raise ValueError("Export max-output-mib must be [16,65536]")
    record = load(args.capture)
    if record.get("status") != "passed" or record.get("capture_completed") is not True:
        raise ValueError("Export requires a completed valid connected capture")
    plan = record["plan"]
    verify_plan(plan)
    verify_file(record["trace"])
    output = Path(args.output).resolve()
    output.mkdir(parents=True, exist_ok=False)
    result = {"schema_version": 1, "status": "running", "capture": file_identity(args.capture),
              "trace": record["trace"], "plan": plan, "stages": {}, "started_utc": utc(), "export_valid": False,
              "max_output_bytes_per_stage": max_output_mib * 1024 * 1024,
              "quota_scope": "Polling guard for each native export's stdout+stderr; individual writes may transiently exceed it. Temporary disk-backed analysis storage is separate and is removed after analysis.",
              "source_contract": "https://github.com/wolfpld/tracy/blob/v0.14.1/csvexport/src/csvexport.cpp"}
    try:
        result["controller_token"] = require_nonadmin()
        exe = plan["tools"]["csvexport"]["path"]
        export_stage(result, [exe, "--help"], output, "help", args.timeout_seconds, max_output_mib * 1024 * 1024)
        help_text = (output / "help.stdout.txt").read_text(encoding="utf-8", errors="replace") + (output / "help.stderr.txt").read_text(encoding="utf-8", errors="replace")
        if "tracy-csvexport " + TRACY_VERSION not in help_text or "--self" not in help_text or "--unwrap" not in help_text:
            raise ValueError("Actual csvexport help differs from matched pinned tool semantics")
        for name, flags in (("inclusive", []), ("self", ["-e"])):
            export_stage(result, [exe, "-u", "-s", "\t", *flags, record["trace"]["path"]], output, name,
                         args.timeout_seconds, max_output_mib * 1024 * 1024)
        result["analysis"] = analyze_zones(output / "inclusive.stdout.txt", output / "self.stdout.txt", plan["frames"],
                                          plan["target_environment"]["RENDERER_TRACY_CAPTURE_ID"])
        result.update(status="passed", export_valid=True, trace_content_verified=True)
    except BaseException as error:
        result.update(status="failed", failure=f"{type(error).__name__}: {error}")
        raise
    finally:
        result["finished_utc"] = utc()
        write_json(output / "export.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="action", required=True)
    for action in ("plan", "capture"):
        command = subparsers.add_parser(action)
        command.add_argument("--build-manifest", type=Path, required=True)
        command.add_argument("--capture-exe", type=Path)
        command.add_argument("--csvexport-exe", type=Path)
        command.add_argument("--tool-provenance", type=Path)
        command.add_argument("--mode", choices=("connected", "disconnected"), default="connected")
        command.add_argument("--api", choices=("vulkan", "d3d12"), required=True)
        assets = command.add_mutually_exclusive_group(required=True)
        assets.add_argument("--manifest", type=Path)
        assets.add_argument("--fixture", action="store_true")
        command.add_argument("--view", default="route")
        for name, default in (("frames", 1800), ("warmup", 3600), ("width", 1920), ("height", 1080), ("inflight", 2)):
            command.add_argument("--" + name, type=int, default=default)
        command.add_argument("--timeout-seconds", type=float, default=300)
        command.add_argument("--flush-timeout-seconds", type=float, default=120)
        command.add_argument("--max-output-mib", type=int, default=2048)
        command.add_argument("--cwd", type=Path, default=ROOT)
        command.add_argument("--output", type=Path, required=True)
    command = subparsers.add_parser("export")
    command.add_argument("--capture", type=Path, required=True)
    command.add_argument("--output", type=Path, required=True)
    command.add_argument("--timeout-seconds", type=float, default=120)
    command.add_argument("--max-output-mib", type=int, default=2048,
                         help="Polling quota per native export, 16..65536 MiB; analysis temporary storage is separate")
    command = subparsers.add_parser("analyze")
    command.add_argument("--export", dest="export_path", type=Path, required=True)
    command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.action in ("plan", "capture"):
            plan = make_plan(args)
            result = plan if args.action == "plan" else capture(plan)
        elif args.action == "export":
            result = export(args)
        else:
            record = load(args.export_path)
            if record.get("export_valid") is not True:
                raise ValueError("Analysis requires a successful identified export")
            for stage in ("inclusive", "self"):
                verify_file(record["stages"][stage]["stdout"])
            result = analyze_zones(record["stages"]["inclusive"]["stdout"]["path"], record["stages"]["self"]["stdout"]["path"], record["plan"]["frames"],
                                   record["plan"]["target_environment"]["RENDERER_TRACY_CAPTURE_ID"])
            if args.output.exists():
                raise ValueError("Analysis output must be new")
            write_json(args.output, result)
        print(json.dumps(result if args.action == "plan" else {"status": result.get("status", "passed"), "action": args.action}, indent=2))
    except (ValueError, OSError, KeyError, RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"Tracy {args.action} failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
