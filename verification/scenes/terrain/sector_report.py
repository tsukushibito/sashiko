"""Summarize an unbroken foreground sector run, including independent submissions."""

import argparse
import json
import math
import re
from collections import Counter, defaultdict
from pathlib import Path
from statistics import mean

from ground_pages import samples


def distribution(values):
    ordered = sorted(values)
    return {k: ordered[math.ceil(len(values) * p) - 1] / 1e6
            for k, p in (("p50", .5), ("p95", .95), ("p99", .99), ("max", 1))}


def counters(line):
    return {k: int(v) for k, v in re.findall(r"\b([a-z_]+): (\d+)(?=[, }])", line)}


def vt_counters(line):
    # The directory and physical VT both report evictions and errors.
    prefix, rest = line.split("inputs: GroundSourceStats {", 1)
    inputs, other = rest.split("}", 1)
    return dict(**counters(prefix + other), inputs=counters(inputs))


def snapshot(line):
    host = list(map(int, re.findall(r"calls: (\d+)", line)))
    match = re.search(r"native: (\[.*?\])", line)
    if match is None:
        raise ValueError("missing renderer counters")
    native = json.loads(match[1])
    if len(host) != 7 or len(native) != 9 or "overflowed: false" not in line:
        raise ValueError("incomplete memory report")
    # The last native counter is Reset, not a resource lifetime event.
    return dict(rust=sum(host[:4]), vma=sum(host[4:]), native=sum(native[:8]))


def report(path, warmup):
    if warmup < 0:
        raise ValueError("negative warmup")
    log = path.with_suffix(".log").read_text(encoding="utf-8").splitlines()
    cpu = json.loads(path.with_suffix(".json").read_bytes())

    def line(prefix):
        records = [s for s in log if s.startswith(prefix)]
        if len(records) != 1:
            raise ValueError(f"{path}: expected one {prefix!r} line")
        return records[0]

    scene = line("terrain atlas final ")
    world = line("terrain collision final ")
    pages = line("ground VT final ")
    memory = json.loads(line("renderer memory ").removeprefix("renderer memory "))
    for raw in (scene, world, pages):
        if re.search(r"failed: [1-9]", raw):
            raise ValueError(f"{path}: failed transfer")
    for raw in (scene, pages):
        q = counters(raw)
        if q["submissions"] != q["gpu_samples"]:
            raise ValueError(f"{path}: not all submissions have GPU timings")
    if counters(scene)["dropped"]:
        raise ValueError(f"{path}: exhausted instance limit")
    traces = defaultdict(list)
    traffic = Counter()
    for times, counts, _ in samples(path, warmup):
        for k, v in times.items():
            traces[k].append(v)
        traffic.update(counts)
    count = len(traces["interval"])
    if not count or cpu["frames"] != count:
        raise ValueError(f"{path}: CPU accounting period does not match")
    with path.open(encoding="utf-8") as f:
        next(f)
        active = 0
        for i, raw in enumerate(f, 1):
            if i <= warmup:
                continue
            frame = json.loads(raw)
            active += frame["counters"].get("window.focused", 0)
            for key in ("update", "draw", "terrain_drops", "presentation", "submit", "frame_pacing",
                        "present_delay"):
                traces[key].append(frame["spans"].get(key, {}).get("ns", 0))
    if active != count:
        raise ValueError(f"{path}: {active}/{count} focused")
    changes = snapshot(next(s for s in log if "..last presentation Snapshot" in s))
    drain = snapshot(line("renderer drain Snapshot"))
    if (not counters(scene)["meshes"] and not counters(world)["discarded"]
            and counters(world)["published"] <= 9 and changes["rust"]):
        raise ValueError(f"{path}: steady terrain must be allocation free")
    if changes["native"] or changes["vma"] or any(drain.values()):
        raise ValueError(f"{path}: native churn or heap operations while draining")
    timings = {k: distribution(v) for k, v in traces.items()}
    fps = 1e9 / mean(traces["interval"])
    gpu = timings["combined_gpu"]
    limits = {"fps": fps >= 59.5, "p95": gpu["p95"] <= 14, "p99": gpu["p99"] <= 16.67,
              "interval": timings["interval"]["p99"] <= 18}
    return dict(run=path.stem, warmup=warmup, samples=count, focused=active,
                fps=fps, ms=timings, passed=limits, traffic=dict(traffic),
                thread_ms=cpu["thread_ns"] / 1e6 / count, thread=cpu["frame_thread"],
                process_ms=cpu["process_ns"] / 1e6 / count, renderer=memory,
                sector=counters(scene), collision=counters(world), vt=vt_counters(pages),
                complete="complete: true" in scene, collision_ready="complete: true" in world,
                events=changes, drain=drain)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--warmup", type=int, default=60)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("runs", nargs="+", type=Path)
    args = parser.parse_args()
    results = [report(p, args.warmup) for p in args.runs]
    args.output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    for row in results:
        cost = row["ms"]["combined_gpu"]
        print(row["run"], f"{row['fps']:.3f} FPS, GPU p95/p99 {cost['p95']:.3f}/{cost['p99']:.3f} ms,"
              f" interval p99 {row['ms']['interval']['p99']:.3f} ms", row["events"])
