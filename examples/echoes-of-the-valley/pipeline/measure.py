"""Sample Echoes' Windows process and dedicated GPU memory during one run."""

import argparse
import json
from pathlib import Path
import subprocess
import time


def measure(process, timeout):
    import psutil
    import win32pdh as pdh

    proc = psutil.Process(process.pid)
    prefix = f"pid_{process.pid}_"
    query = pdh.OpenQuery()
    start = time.monotonic()
    rows = []
    try:
        counter = pdh.AddEnglishCounter(query, r"\GPU Process Memory(*)\Dedicated Usage")
        while process.poll() is None:
            elapsed = time.monotonic() - start
            if elapsed > timeout:
                raise subprocess.TimeoutExpired(process.args, timeout)
            try:
                mem = proc.memory_info()
            except psutil.NoSuchProcess:
                break
            pdh.CollectQueryData(query)
            try:
                values = pdh.GetFormattedCounterArray(counter, pdh.PDH_FMT_LARGE)
            except pdh.error:
                values = {}  # No process instance before the device is opened.
            dedicated = [v for k, v in values.items() if k.startswith(prefix)]
            rows.append({
                "seconds": elapsed,
                "private_bytes": mem.private,
                "working_set": mem.rss,
                "dedicated_gpu": sum(dedicated) if dedicated else None,
            })
            time.sleep(0.25)
    finally:
        pdh.CloseQuery(query)
    if not any(row["dedicated_gpu"] for row in rows):
        raise RuntimeError("missing GPU Process Memory samples for the game PID")
    peak = {
        key: max(row[key] for row in rows if row[key] is not None)
        for key in ("private_bytes", "working_set", "dedicated_gpu")
    }
    return {"peak_bytes": peak, "samples": rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--capture", action="store_true", help="also request the game's stream report")
    parser.add_argument("--timeout", type=float, default=900)
    parser.add_argument("exe", type=Path)
    parser.add_argument("assets", type=Path)
    parser.add_argument("output", type=Path, help="fresh directory for this run")
    parser.add_argument("options", nargs=argparse.REMAINDER, help="game arguments such as --tour --vulkan")
    args = parser.parse_args()
    if {"--user", "--assets", "--stream-report"}.intersection(args.options):
        parser.error("the runner supplies the asset, save and report paths")
    out = args.output
    out.mkdir(parents=True)
    user = out / "player"
    (user / "options").mkdir(parents=True)
    # Exercise the live mixer and its tails without playing sound to the user.
    (user / "options" / "data.json").write_text(json.dumps({
        "version": 1, "data": {"volume": 0, "sensitivity": 5, "high": False},
    }), encoding="utf8")
    cmd = [args.exe, "--assets", args.assets, "--user", user, *args.options]
    if args.capture:
        cmd.extend(["--stream-report", out / "stream.json"])
    with (out / "game.log").open("wb") as log:
        with subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT) as game:
            try:
                result = measure(game, args.timeout)
                if game.wait(timeout=5):
                    raise subprocess.CalledProcessError(game.returncode, cmd)
            finally:
                if game.poll() is None:
                    game.kill()
    (out / "memory.json").write_text(json.dumps(result, indent=2), encoding="utf8")
    print(result["peak_bytes"])
    if args.capture:
        report = json.loads((out / "stream.json").read_bytes())
        print(report["pool"])
        if "--tour" in args.options and "--frames" not in args.options and not report["progress"]["won"]:
            raise RuntimeError("tour did not finish")


if __name__ == "__main__":
    main()
