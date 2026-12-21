"""Summarize vt-inspect results. Uses only the Python standard library."""

import argparse
import csv
import json
import math
import statistics
from pathlib import Path


def require(valid, label):
    if not valid:
        raise ValueError(label)


def counts(values, length):
    return (isinstance(values, list) and len(values) == length
            and all(type(v) is int and v >= 0 for v in values))


def timing(row, name, samples):
    samples = sorted(v for v in samples if v is not None)
    require(all(math.isfinite(v) and v >= 0 for v in samples), name)
    row[name + "_p50"] = statistics.median(samples) if samples else None
    for p in (95, 99):
        row[f"{name}_p{p}"] = samples[math.ceil(len(samples) * p / 100) - 1] if samples else None


def summarize(doc, run):
    frames = run["frames"]
    virtual = run["mode"] == "virtual"
    turn = doc["turn"]
    require(turn == len(frames) // 2 and turn > 0, "turn")
    summary = run["summary"]
    image = summary["image_bytes"] + summary["feedback_bytes"]
    require(0 < image <= doc["budget"], "texture budget")
    prior = peak = 0
    for i, frame in enumerate(frames):
        n = frame["samples"]
        require(i == frame["frame"] and n > 0, "empty or missing frame")
        require(0 <= frame["exact"] <= n and 0 <= frame["root_fallback"] <= n - frame["exact"],
                "coverage")
        require(counts(frame["demand"], 32) and counts(frame["supplied"], 32)
                and sum(frame["demand"]) == sum(frame["supplied"]) == n, "mip histogram")
        delta = frame["bytes"] - prior
        require(0 <= delta <= doc["transfer_limit"], "transfer budget")
        prior = frame["bytes"]
        peak = max(peak, delta)
        if doc["profile"]:
            require(all(frame[k] is not None for k in
                        ("gpu_us", "opaque_gpu_us", "feedback_gpu_us")), "missing GPU timestamps")
    require(prior == summary["transfer_bytes"], "transfer total")

    def fraction(records):
        return 100 * sum(r["exact"] for r in records) / sum(r["samples"] for r in records)

    for key, records in (("mean_target_pct", frames), ("settled_pct", frames[len(frames) * 9 // 10:]),
                         ("before_turn_pct", [frames[turn-1]]), ("at_turn_pct", [frames[turn]])):
        require(math.isclose(fraction(records), summary[key], abs_tol=1e-6), key)

    expected = None
    if doc["route"] in {"tour", "jump"}:
        expected = next((i - turn for i in range(turn, len(frames) - 2)
                         if all(f["exact"] * 100 >= f["samples"] * 95 for f in frames[i:i+3])), None)
    require((summary["recovery_95"] or {}).get("frames") == expected, "recovery")
    require(0 <= summary["directory_bytes"] <= summary["image_bytes"], "directory budget")
    assets = doc["assets"]
    row = {
        "scene": doc["scene"], "backend": doc["backend"], "mode": run["mode"],
        "route": doc["route"], "km": doc["km"] if doc["scene"] == "wide" else None,
        "screen": "x".join(map(str, doc["screen"])), "pipelined": doc["pipelined"],
        "profile": doc["profile"], "validation": doc["validation"], "capture": doc["capture"],
        "paced_60": doc.get("paced_60", False),
        "queue": doc["queue"], "reference_grid": doc.get("reference_grid"),
        "prefetch_frames": doc["prefetch_frames"],
        "divisor": doc["divisor"], "separate": doc["separate_charts"],
        "page_side": assets[0]["page_side"] if virtual else None,
        "assets": len(assets), "draws": doc["draws"], "budget": doc["budget"],
        "transfer_limit": doc["transfer_limit"], "allocated_bytes": image,
        "virtual_pages": sum(a["virtual_pages"] for a in assets) if virtual else None,
        "slots": sum(a["slots"] for a in assets) if virtual else None,
        "repeat": run["repeat"], "frames": len(frames), "peak_bytes": peak,
        "root_pct": (100 * sum(f["root_fallback"] for f in frames)
                     / sum(f["samples"] for f in frames)) if virtual else None,
        "peak_pending": max(f["pending_reads"] + f["waiting_for_copy"] for f in frames),
        "peak_resident": max(f["resident_slots"] for f in frames),
    }
    for key in ("mean_target_pct", "settled_pct", "before_turn_pct", "at_turn_pct",
                "directory_bytes", "transfer_bytes", "uploads", "evictions", "worker_us",
                "dropped_votes", "deferred"):
        row[key] = summary[key]
    row["recovery_frames"] = (summary["recovery_95"] or {}).get("frames")
    active = [f for f in frames if not f["captured"]]
    for name in ("gpu_us", "feedback_gpu_us", "opaque_gpu_us", "submit_us", "feedback_us",
                 "us", "cadence_us"):
        timing(row, name, [f[name] for f in active])
    row["transfer_graphs"] = len(run["transfer_gpu_us"])
    timing(row, "transfer_gpu_us", run["transfer_gpu_us"])
    memory = run["allocations"]
    if memory is not None:
        require(memory["overflow"] is False and counts(memory["native_events"], 9)
                and counts(memory["rust_calls"], 4) and counts(memory["vma_host_calls"], 3),
                "counter integrity")
    row["rust_calls"] = sum(memory["rust_calls"]) if memory else None
    row["vma_host_calls"] = sum(memory["vma_host_calls"]) if memory else None
    row["resource_events"] = sum(memory["native_events"][:-1]) if memory else None
    return row


def read(path):
    src = path / "results.json" if path.is_dir() else path
    doc = json.loads(src.read_bytes())
    require(doc["scene"] in {"terrain", "shared", "wide", "charts", "bistro"}, "scene")
    require(doc["route"] in {"tour", "jump", "walk", "dash", "drive", "flight"}, "route")
    require(doc["backend"] in {"vulkan", "d3d12"}, "backend")
    require(len(doc["screen"]) == 2 and all(isinstance(n, int) and n > 0 for n in doc["screen"]),
            "screen")
    require(1 <= doc["repeats"] <= 16 and 1 <= doc["queue"] <= 128, "trial limits")
    require(0 <= doc["prefetch_frames"] <= 12, "prefetch")
    reference = doc.get("reference_grid")
    if reference is not None:
        require(isinstance(reference, str) and len(reference) == 64 and all(c in "0123456789abcdef" for c in reference), "grid digest")
    expected = set(range(doc["repeats"]))
    modes = {run["mode"] for run in doc["results"]}
    require(modes in ({"virtual"}, {"virtual", "mip", "resident"}), "mode")
    require(len(doc["results"]) == len(expected) * len(modes), "repeat count")
    for mode in modes:
        require({r["repeat"] for r in doc["results"] if r["mode"] == mode} == expected, "repeat")
    return [summarize(doc, run) for run in doc["results"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path, help="result directories or JSON files")
    parser.add_argument("--output", type=Path, required=True, help="new report directory")
    args = parser.parse_args()
    rows = []
    grids = {}
    for number, path in enumerate(args.inputs, 1):
        try:
            for row in read(path):
                if row["reference_grid"]:
                    address = tuple(row[k] for k in ("backend", "km", "route", "page_side",
                                                     "screen", "frames"))
                    digest = row["reference_grid"]
                    require(grids.setdefault(address, digest) == digest, "reference grid differs")
                rows.append({"input": number, **row})
        except (OSError, KeyError, IndexError, TypeError, ValueError, OverflowError, AttributeError) as exc:
            parser.error(f"{path}: {exc}")
    data = json.dumps(rows, ensure_ascii=False, allow_nan=False, indent=2)
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    page = template.replace("__VT_ROWS__", data.replace("<", r"\u003c"))
    args.output.mkdir(parents=True)
    with (args.output / "summary.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    (args.output / "summary.json").write_text(data + "\n", encoding="utf-8")
    (args.output / "index.html").write_text(page, encoding="utf-8")
    print(f"{len(rows)} runs from {len(args.inputs)} inputs")


if __name__ == "__main__":
    main()
