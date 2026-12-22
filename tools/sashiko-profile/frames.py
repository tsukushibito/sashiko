"""Profile Sashiko WindowGame sessions and query saved data without a GUI."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import sqlite3

import frame_capture as capture
import frame_data as data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("setup", help="install verified portable Tracy tools without elevation")
    doctor = commands.add_parser("doctor", help="probe this host without starting a game")
    offline = commands.add_parser("index", help="index a FrameReport from any WindowGame")
    offline.add_argument("file", type=Path)
    offline.add_argument("--output", type=Path, required=True)
    offline.add_argument("--label", default="WindowGame")
    offline.add_argument("--api", choices=("d3d12", "vulkan"), required=True)
    offline.add_argument("--warmup", type=int, default=0)
    run = commands.add_parser("run", help="record a fixed-length tour in a new directory")
    for command in (doctor, run):
        command.add_argument("--assets", type=Path, default=os.getenv("SASHIKO_PROFILE_ASSETS"))
        command.add_argument("--recipe", type=Path, help="project-specific arguments and additional measured inputs")
    run.add_argument("--preset", required=True)
    run.add_argument("--mode", choices=capture.MODES, default="frame")
    run.add_argument("--api", choices=["d3d12", "vulkan"], default="d3d12")
    run.add_argument(
        "--cpu", choices=["system", "high-qos", "cpu-sets", "performance-cores"], default="system",
        help="game thread setting, or performance-cores for the process-wide affinity + HighQoS control",
    )
    for command in (run, offline):
        modes = command.add_mutually_exclusive_group()
        modes.add_argument("--present-mode", choices=("fifo", "immediate", "mailbox"))
        if command is run:
            modes.add_argument("--no-vsync", dest="present_mode", action="store_const", const="immediate")
        else:
            modes.add_argument("--vsync", action=argparse.BooleanOptionalAction)
        command.add_argument("--max-fps", type=int)
    run.add_argument("--render-threads", help="scene preparation participants including the host (auto or N)")
    run.add_argument("--frames", type=int, default=960, help="total including warmup")
    run.add_argument("--warmup", type=int, default=120)
    run.add_argument("--repeat", type=int, default=1)
    run.add_argument("--timeout", type=int, default=300)
    run.add_argument("--issue", default=os.getenv("SASHIKO_ISSUE"))
    run.add_argument("--output", type=Path, help="new directory, defaults to task-runs/ISSUE/<unique>")
    run.add_argument("--exe", type=Path, required=True, help="game executable implementing the capture protocol")
    run.add_argument("--cwd", type=Path, default=Path.cwd())
    run.add_argument("--build", default="provided", help="build feature label")
    run.add_argument("--snapshot", action="store_true", help="copy the built executable before launch")
    run.add_argument("--memory", action="store_true", help="include memory-profiling counters")
    run.add_argument("--stall-at", type=int, help="test only, insert one 40ms delay")
    for name in (
        "summary",
        "frame",
        "slow",
        "zones",
        "callers",
        "timeline",
        "overview",
        "breakdown",
        "compare",
    ):
        p = commands.add_parser(name)
        p.add_argument("run", type=Path)
        if name in ("summary", "frame"):
            p.add_argument("--full", action="store_true")
        if name in ("frame", "zones"):
            p.add_argument("frame", type=int)
        if name == "zones":
            p.add_argument("--thread", help="thread ID or all, includes complete zones inside the frame")
        if name == "callers":
            p.add_argument("name", help="exact zone name, whole capture")
        if name in ("slow", "zones", "callers"):
            p.add_argument("--top", type=int, default=10)
        if name == "compare":
            p.add_argument("after", type=Path)
        if name in ("timeline", "overview", "breakdown", "compare"):
            p.add_argument("--output", type=Path, help="PNG path, compare prints JSON unless specified")
        if name == "timeline":
            p.add_argument("--frame", type=int, help="default is slowest measured frame")
        if name in ("frame", "timeline"):
            p.add_argument("--around", type=int, default=0 if name == "frame" else 2)
    a = parser.parse_args()
    if not 0 <= getattr(a, "around", 0) <= 100 or not 1 <= getattr(a, "top", 1) <= 100:
        parser.error("--around must be 0..100 and --top 1..100")
    if a.action in ("index", "run"):
        if a.max_fps is not None and not 1 <= a.max_fps <= 65535:
            parser.error("--max-fps must be 1..65535")
        if a.present_mode == "mailbox" and a.api != "vulkan":
            parser.error("mailbox requires --api vulkan")
    match a.action:
        case "doctor":
            return capture.doctor(a.assets, a.recipe)
        case "setup":
            return capture.setup()
        case "index":
            return data.import_report(a.file, a.output, a.label, a.api, a.warmup, a.vsync, a.present_mode, a.max_fps)
        case "run":
            a.present_mode = a.present_mode or "fifo"
            return capture.launch(a)
        case "summary":
            return data.summary(a.run, a.full)
        case "frame":
            return data.details(a.run, a.frame, a.around, a.full)
        case "zones":
            return data.zones(a.run, a.frame, a.top, a.thread)
        case "callers":
            return data.callers(a.run, a.name, a.top)
        case "slow":
            return data.slow(a.run, a.top)
        case "compare" if not a.output:
            return data.compare(a.run, a.after)
        case _:
            import frame_images

            return frame_images.render(a)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), ensure_ascii=True, allow_nan=False))
    except (
        OSError,
        ValueError,
        RuntimeError,
        KeyError,
        ImportError,
        sqlite3.Error,
        subprocess.SubprocessError,
    ) as error:
        print(json.dumps({"error": str(error)}), file=sys.stderr)
        sys.exit(1)
