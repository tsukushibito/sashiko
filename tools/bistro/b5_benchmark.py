"""Measure the integrated Bistro scene on an ordinary Windows host."""

import argparse
import ctypes
from ctypes import wintypes
import os
import sys
from pathlib import Path
import re
import statistics
import subprocess
import time

import measure_runtime as renderer_measure
from b5_evidence import (
    INSTANCES, PIPELINES, SAMPLES, SUBMISSIONS, attempt_directory, render_modes,
    validate_loaded_manifests, write_checkpoint,
)
from compare_runtime import digest, load_json
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cpu_profile import host_policy
from resource_acceptance import require, write_json


APIS = ("vulkan", "d3d12")
SCENARIOS = (("offscreen", False), ("offscreen", True), ("window-vsync", True),
             ("window-tearing", True))
FRAMES = {"view": "route", "width": 1920, "height": 1080, "frames": 5400,
          "warmup": 3600, "inflight": 2}
WINDOW_FRAMES = {**FRAMES, "frames": 600, "warmup": 120}


def charged_cpu_scalars(cpu, frames):
    """Whole-window OS accounting; these means have no per-frame percentiles."""
    keys = ("qpc_start", "qpc_end", "qpc_frequency", "process_kernel_100ns", "process_user_100ns",
            "main_thread_kernel_100ns", "main_thread_user_100ns")
    if type(frames) is not int or frames <= 0 or any(type(cpu.get(k)) is not int or cpu[k] < 0 for k in keys):
        raise ValueError("Invalid charged CPU boundary counters")
    ticks = cpu["qpc_end"] - cpu["qpc_start"]
    if ticks <= 0 or cpu["qpc_frequency"] <= 0:
        raise ValueError("Invalid charged CPU QPC window")
    wall_ms = ticks * 1000 / cpu["qpc_frequency"]
    process = (cpu["process_kernel_100ns"] + cpu["process_user_100ns"]) / 10000
    caller = (cpu["main_thread_kernel_100ns"] + cpu["main_thread_user_100ns"]) / 10000
    # OS process/thread counters are read sequentially at each boundary; their
    # intervals differ slightly. Do not demand a strict subset inequality.
    if process <= 0 or caller <= 0:
        raise ValueError("Charged CPU window must contain process and caller execution")
    return {"process_charged_cpu_ms_per_frame": process / frames,
            "caller_thread_charged_cpu_ms_per_frame": caller / frames,
            "qpc_wall_ms_per_frame": wall_ms / frames,
            "throughput_frames_per_second": frames * 1000 / wall_ms}


def ordinary_host_token(pid=None):
    """Use the existing host-evidence token classes 20/29 for this exact PID.

    Matches tools/tracy/windows.py and the checked cpu-opt host_token helper,
    with one limited-information process handle shared by both queries.
    """
    require(sys.platform == "win32", "Formal comparison requires a Windows ordinary host")
    pid = pid or os.getpid()
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    security = ctypes.WinDLL("advapi32", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    security.OpenProcessToken.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.POINTER(wintypes.HANDLE)]
    security.GetTokenInformation.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p,
                                           wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
    process = kernel.OpenProcess(0x1000, False, pid)
    if not process:
        raise ctypes.WinError(ctypes.get_last_error())
    token = wintypes.HANDLE()
    try:
        if not security.OpenProcessToken(process, 8, ctypes.byref(token)):
            raise ctypes.WinError(ctypes.get_last_error())
        result = {"pid": pid, "supported": True}
        for field, information_class in (("token_elevation", 20), ("token_is_app_container", 29)):
            value, returned = wintypes.DWORD(), wintypes.DWORD()
            if not security.GetTokenInformation(token, information_class, ctypes.byref(value),
                                                ctypes.sizeof(value), ctypes.byref(returned)):
                raise ctypes.WinError(ctypes.get_last_error())
            require(returned.value == ctypes.sizeof(value), "Unexpected process token record size")
            result[field] = value.value
        require(result["token_elevation"] == 0 and result["token_is_app_container"] == 0,
                "Controller and targets require TokenElevation=0 and TokenIsAppContainer=0")
        return result
    finally:
        if token:
            kernel.CloseHandle(token)
        kernel.CloseHandle(process)


def observe_target(pid, cpu_policy):
    token = ordinary_host_token(pid)
    token["cpu_policy"] = host_policy.apply(pid, cpu_policy)
    return token


def distribution(values):
    return {"mean": statistics.mean(values), "p50": renderer_measure.percentile(values, .5),
            "p95": renderer_measure.percentile(values, .95), "p99": renderer_measure.percentile(values, .99),
            "minimum": min(values), "maximum": max(values)}


def renderer_metrics(report, condition, window):
    mode = {"api": condition["variant"], "gpu_timing": "on" if condition["timing"] else "off"}
    legacy = renderer_measure.validate_report(report, mode, window)
    samples = report["measurement"].get("frame_samples")
    require(isinstance(samples, list) and len(samples) == window["frames"], "Complete raw Renderer samples are required")
    values = {name + "_ms": [] for name in renderer_measure.PHASES}
    values.update({key: [] for key in ("poll_calls_ms", "yield_ms", "active_host_ms", "iteration_ms")})
    if condition["timing"]:
        values["gpu_ms"] = []
    for index, sample in enumerate(samples):
        require(type(sample["frame"]) is int and sample["frame"] == index, "Renderer raw frame identity is discontinuous")
        phases = sample["phase_ns"]
        require(isinstance(phases, list) and len(phases) == 5, "Renderer raw phase array must have five entries")
        for value in phases:
            renderer_measure._integer(value, "phase_ns")
        for key in ("poll_calls_elapsed_ns", "yield_elapsed_ns", "active_host_elapsed_ns", "iteration_wall_ns"):
            renderer_measure._integer(sample[key], key)
        active = sum(phases[:3]) + sample["poll_calls_elapsed_ns"] + phases[4]
        require(sample["active_host_elapsed_ns"] == active, "Active host elapsed includes missing or overlapping work")
        require(sample["poll_calls_elapsed_ns"] + sample["yield_elapsed_ns"] <= phases[3],
                "Poll and yield accounting exceeds the containing retire phase")
        for name, value in zip(renderer_measure.PHASES, phases):
            values[name + "_ms"].append(value / 1e6)
        for metric, key in (("poll_calls_ms", "poll_calls_elapsed_ns"), ("yield_ms", "yield_elapsed_ns"),
                            ("active_host_ms", "active_host_elapsed_ns"), ("iteration_ms", "iteration_wall_ns")):
            values[metric].append(sample[key] / 1e6)
        if condition["timing"]:
            renderer_measure._integer(sample["gpu_ns"], "gpu_ns", positive=True)
            values["gpu_ms"].append(sample["gpu_ns"] / 1e6)
        else:
            require("gpu_ns" in sample and sample["gpu_ns"] is None, "Timing-disabled samples must have null GPU time")
    for phase, name in enumerate(renderer_measure.PHASES):
        require(sum(sample["phase_ns"][phase] for sample in samples) == report["measurement"]["phase_totals_ns"][name],
                "Raw Renderer phases do not reproduce reported totals")
    if condition["timing"]:
        require(sum(sample["gpu_ns"] for sample in samples) == report["measurement"]["gpu"]["total_ns"],
                "Raw GPU samples do not reproduce the reported total")
        require(min(sample["gpu_ns"] for sample in samples) == report["measurement"]["gpu"]["min_ns"]
                and max(sample["gpu_ns"] for sample in samples) == report["measurement"]["gpu"]["max_ns"],
                "Raw GPU extrema do not reproduce the report")
    scalars = {"wall_ms_per_frame": legacy["wall_ns_per_frame"] / 1e6,
               "process_charged_cpu_ms_per_frame": legacy["process_cpu_ns_per_frame"] / 1e6,
               "main_thread_charged_cpu_ms_per_frame": legacy["main_thread_cpu_ns_per_frame"] / 1e6,
               "offscreen_throughput_fps": legacy["throughput_frames_per_second"]}
    stationary = report["measurement"]["steady_state_window"]
    for key in ("frames", "host_pending_at_start", "host_pending_at_end", "wall_ns"):
        renderer_measure._integer(stationary[key], key, positive=True)
    renderer_measure._integer(report["measurement"]["drain_tail_wall_ns"], "drain_tail_wall_ns")
    require(stationary["frames"] == window["frames"]
            and stationary["host_pending_at_start"] == stationary["host_pending_at_end"] == window["inflight"],
            "Stationary CPU window must preserve the requested pipeline occupancy")
    require(type(stationary["wall_ns"]) is int and 0 < stationary["wall_ns"] <= report["measurement"]["wall_ns"]
            and stationary["wall_ns"] + report["measurement"]["drain_tail_wall_ns"] == report["measurement"]["wall_ns"],
            "Stationary interval and retained drain tail must reproduce complete ROI wall")
    full_cpu, stationary_cpu = report["measurement"]["cpu"], stationary["cpu"]
    require(stationary_cpu["qpc_start"] == full_cpu["qpc_start"]
            and stationary_cpu["qpc_frequency"] == full_cpu["qpc_frequency"]
            and stationary_cpu["qpc_end"] <= full_cpu["qpc_end"],
            "Stationary CPU window must start with, and remain inside, the complete ROI")
    for key in ("process_kernel_100ns", "process_user_100ns", "main_thread_kernel_100ns", "main_thread_user_100ns"):
        require(stationary_cpu[key] <= full_cpu[key], "Stationary CPU cost exceeds the retained complete ROI")
    scalars.update({"stationary_" + name: value for name, value in
                    charged_cpu_scalars(stationary["cpu"], window["frames"]).items()})
    scalars["drain_tail_wall_ms"] = report["measurement"]["drain_tail_wall_ns"] / 1e6
    return {"distributions": {name: distribution(data) for name, data in values.items()}, "scalars": scalars,
            "build_to_observed_completion_latency": legacy["individual_frame_wall_ns"]}


def series(values):
    require(all(type(value) is int and value >= 0 for value in values), "Invalid raw timing")
    return distribution([value / 1e6 for value in values])


def adapter_state():
    command = ["nvidia-smi",
               "--query-gpu=name,temperature.gpu,clocks.current.graphics,clocks.current.memory",
               "--format=csv,noheader"]
    raw = subprocess.check_output(command, text=True, timeout=10)
    matches = [line.split(", ") for line in raw.splitlines() if "RTX 3060" in line]
    require(len(matches) == 1, "The measurement host must expose one RTX 3060")
    fields = ("adapter", "temperature_c", "graphics_clock", "memory_clock")
    return dict(zip(fields, matches[0], strict=True))


def summarize_window(report, frames):
    count = frames["frames"]
    stats = report["timing"]
    require(report["presentation"] and report["warmup"] == frames["warmup"]
            and report["accepted"] == count + report["warmup"],
            "Incomplete Window run")
    require((report["initial_width"], report["initial_height"]) ==
            (frames["width"], frames["height"]), "Window output dimensions changed")
    require(report["pending_on_exit"] > 0, "Window did not exercise pending shutdown")
    require(len(stats["frame_intervals_ns"]) == len(stats["frame_phases_ns"]) == count,
            "Incomplete caller Window timings")
    require(len(stats["graph_samples"]) == count and len(stats["present_samples"]) >= count,
            "Incomplete native Window timings")
    result = {"frame_interval_ms": series(stats["frame_intervals_ns"]),
              "mean_wall_ms": stats["wall_ns"] / 1e6 / count,
              "present_calls": stats["present_calls"],
              "mean_present_call_ms": stats["present_elapsed_ns"] / 1e6 / stats["present_calls"],
              "poll_per_frame_ms": stats["graph_poll_elapsed_ns"] / 1e6 / count,
              "cold_phases_ns": report["setup_phases_ns"],
              "native_memory_at_drain": report["native_memory"]}
    for index, phase in enumerate(stats["phase_order"]):
        result[phase + "_ms"] = series([sample[index] for sample in stats["frame_phases_ns"]])
    for group in ("graph", "present"):
        samples = stats[group + "_samples"]
        result[group] = {key.removesuffix("_ns") + "_ms": series([item[key] for item in samples])
                         for key in samples[0]}
    return result


def input_identity(args):
    paths = ("binary", "manifest", "ibl_manifest")
    if args.window_binary is not None:
        paths += ("window_binary",)
    return {name: digest(getattr(args, name)) for name in paths}


def policy_identity(policy):
    # Bit 0 is the current Parked state. CPU selection ignores it and the
    # state may change while a valid cohort is stopped. Preserve every other
    # topology/allocation field and the actual affinity and QoS contract.
    return {**policy, "cpu_sets": [
        {**record, "flags": record["flags"] & ~1} for record in policy["cpu_sets"]
    ]}


def active_power_scheme():
    raw = subprocess.check_output(["powercfg", "/getactivescheme"]).replace(b"\0", b"")
    match = re.search(rb"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", raw, re.IGNORECASE)
    require(match is not None, "Active Windows power scheme GUID unavailable")
    return match[0].decode("ascii").lower()


def run(args, policy, api, scenario, timed, destination, inputs):
    windowed = scenario != "offscreen"
    frames = WINDOW_FRAMES if windowed else FRAMES
    binary = args.window_binary if windowed and args.window_binary is not None else args.binary
    command = [str(binary), "--api", api, "--manifest", str(args.manifest), "--ibl-manifest",
               str(args.ibl_manifest), "--bloom", "tent", "--output", str(destination),
               "--msaa", str(args.msaa), "--pipeline", args.pipeline,
               "--submission", args.submission, "--instances", args.instances]
    for key, value in frames.items():
        command += [f"--{key}", str(value)]
    if timed:
        command += ["--gpu-timing"]
    if windowed:
        command += ["--windowed", "--vsync", "on" if scenario == "window-vsync" else "off"]
    else:
        command += ["--steady-state-cpu"]
    destination.mkdir(exist_ok=False)
    write_json(destination / "command.json", command)
    before = adapter_state()
    started = time.monotonic_ns()
    with (destination / "stdout.log").open("wb") as out, (destination / "stderr.log").open("wb") as err:
        # Start suspended so affinity and QoS are confirmed before any setup or timing.
        process = subprocess.Popen(command, stdout=out, stderr=err,
                                   creationflags=4 | subprocess.CREATE_NO_WINDOW)
        try:
            token = observe_target(process.pid, policy)
            status = process.wait(timeout=900)
        except BaseException:
            if process.poll() is None:
                process.kill()
            process.wait()
            raise
    require(status == 0, f"{destination.name} failed with status {status}")
    elapsed = time.monotonic_ns() - started
    after = adapter_state()
    path = destination / "report.json"
    report = load_json(path)
    require(report["runtime"]["api"] == api and report["validation"]["mode"] == "disabled"
            and report["validation"]["clean"], f"Wrong runtime or diagnostics {destination}")
    require("RTX 3060" in report["runtime"]["name"] and report["runtime"]["device_luid"] is not None,
            f"Wrong hardware adapter {destination}")
    modes = {"samples": args.msaa, "pipeline": args.pipeline,
             "submission": args.submission, "instances": args.instances}
    require(render_modes(report, windowed=windowed) == modes,
            f"Bistro render modes changed: {destination}")
    validate_loaded_manifests(report, inputs["manifest"], inputs["ibl_manifest"], windowed=windowed)
    if windowed:
        require(report["bloom"] == "tent" and report["vsync"] == (scenario == "window-vsync"),
                "Window quality or pacing request changed")
        metrics = summarize_window(report, frames)
    else:
        require(report["identity"]["bloom"] == "tent", "Offscreen quality changed")
        metrics = renderer_metrics(report, {"variant": api, "timing": timed}, FRAMES)
        metrics["cold_phases_ns"] = report["setup_phases_ns"]
        metrics["native_memory_at_boundaries"] = report["native_memory_at_boundaries"]
    return {"report": str(path), "report_sha256": digest(path), "process_elapsed_ns": elapsed,
            "token": token, "before": before, "after": after,
            "metrics": metrics, "runtime": report["runtime"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "manifest", "ibl-manifest", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--window-binary", type=Path,
                        help="use a separate release executable for the Windows timing cohort")
    parser.add_argument("--resume", action="store_true", help="reuse validated completed runs")
    parser.add_argument("--scenario", action="append", choices=tuple(dict.fromkeys(
        scenario for scenario, _ in SCENARIOS)),
        help="run only the selected scenarios, repeat to select more than one")
    parser.add_argument("--submission", choices=SUBMISSIONS, default="direct")
    parser.add_argument("--instances", choices=INSTANCES, default="off")
    parser.add_argument("--msaa", type=int, choices=SAMPLES, default=1,
                        help="scene sample count for the MSAA comparison cohort")
    parser.add_argument("--pipeline", choices=PIPELINES, default="forward")
    args = parser.parse_args()
    if args.pipeline == "deferred" and args.msaa != 1:
        parser.error("the deferred pipeline requires --msaa 1")
    ordinary_host_token()
    policy = host_policy.plan("performance-cores")
    args.output = args.output.resolve()
    scenarios = tuple((name, timed) for name, timed in SCENARIOS
                      if args.scenario is None or name in args.scenario)
    settings = {"offscreen": FRAMES, "window": WINDOW_FRAMES,
                "scenarios": list(dict.fromkeys(name for name, _ in scenarios)),
                "modes": {"samples": args.msaa, "pipeline": args.pipeline,
                          "submission": args.submission, "instances": args.instances}}
    identity = input_identity(args)
    power_scheme = active_power_scheme()
    progress = args.output / "progress.json"
    if args.resume:
        result = load_json(progress)
        require(type(result.get("schema_version")) is int and result["schema_version"] == 1
                and result["identity"] == identity and result["settings"] == settings
                and result["power_scheme"] == power_scheme
                and policy_identity(result["cpu_policy"]) == policy_identity(policy),
                "Resume identity differs")
        result.setdefault("resume_cpu_policies", []).append(policy)
        for run_id, record in result["runs"].items():
            report = Path(record["report"])
            require(report.resolve().is_relative_to(args.output.resolve())
                    and digest(report) == record["report_sha256"], f"Stored report differs: {run_id}")
    else:
        args.output.mkdir(exist_ok=False)
        result = {"schema_version": 1, "identity": identity, "settings": settings, "cpu_policy": policy,
                  "power_scheme": power_scheme, "runs": {}}
    write_checkpoint(progress, result)
    runs = result["runs"]
    for scenario, timed in scenarios:
        for repeat in range(1, 4):
            for api in APIS if repeat % 2 else reversed(APIS):
                label = f"{scenario}-{'timed' if timed else 'normal'}-{api}-{repeat}"
                if label in runs:
                    continue
                print(label, flush=True)
                require(input_identity(args) == identity, "Benchmark executable or input identity changed")
                destination = attempt_directory(args.output, label)
                record = run(args, policy, api, scenario, timed, destination, identity)
                require(input_identity(args) == identity, "Benchmark executable or input identity changed")
                runs[label] = record
                write_checkpoint(progress, result)
    adapters = {tuple(record["runtime"]["device_luid"]) for record in runs.values()}
    require(len(adapters) == 1, "Runs must use the same physical adapter")
    result["median_window_wall_ms"] = {
        f"{scenario}/{api}": statistics.median(
            record["metrics"]["mean_wall_ms"] for label, record in runs.items()
            if label.startswith(scenario) and f"-{api}-" in label)
        for scenario, _ in scenarios if scenario != "offscreen" for api in APIS
    }
    require(input_identity(args) == identity,
            "Benchmark executable or input identity changed")
    write_checkpoint(args.output / "summary.json", result)


if __name__ == "__main__":
    main()
