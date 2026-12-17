"""Summarize complete runs, including changes relative to the matched baseline."""
import argparse
import json
from pathlib import Path

import numpy as np


def percentiles(rows, field):
    values = [row[field] for row in rows if row.get(field) is not None]
    if not values:
        return None
    values = np.asarray(values, "d") / 1e6
    return dict(zip(("p50", "p95", "p99", "max"),
                    np.percentile(values, [50, 95, 99, 100]).tolist(), strict=True))


def summarize(report):
    cases = {}
    for run in report["series"]:
        case = cases.setdefault(run["case"], {})
        index = run["repeat"]
        measurement = run["measurement"]
        if index in case or len(measurement["samples"]) != report["frames"]:
            raise ValueError(f"invalid repeat {index} for {run['case']}")
        case[index] = measurement

    result = {key: value for key, value in report.items() if key != "series"}
    result["cases"] = summary = {}
    for name, runs in cases.items():
        if set(runs) != set(range(1, report["repeats"] + 1)):
            raise ValueError(f"missing repeat for {name}")
        samples = [row for run in runs.values() for row in run["samples"]]
        counters = [run["memory"] for run in runs.values()]
        memory = None
        if all(counters):
            memory = {"allocation_free": all(m["allocation_free"] for m in counters),
                      "overflow": any(m["overflow"] for m in counters)}
            for group in ("rust", "vma_host", "native"):
                memory[group] = [sum(v) for v in zip(*(m[group] for m in counters), strict=True)]
        wall = sum(r["wall_ns"] for r in runs.values()) / len(samples) / 1e6
        stats = {key: percentiles(samples, key.removesuffix("_ms") + "_ns")
                 for key in ("gpu_ms", "cpu_ms", "interval_ms")}
        stats.update(samples=len(samples), wall_ms=wall, fps=1000/wall, memory=memory)
        for k in ("passes", "draws", "inline_upload_bytes"):
            values = [s[k] for s in samples if s[k] is not None]
            stats[k] = [min(values), max(values)] if values else None
        stats["gpu_p50_by_repeat_ms"] = [
            percentiles(run["samples"], "gpu_ns")["p50"] for _, run in sorted(runs.items())]
        summary[name] = stats

    if not summary:
        raise ValueError("empty benchmark")
    for label, stats in summary.items():
        scene, mode = label.split("-", 1)
        reference = scene + ("-pbr" if mode in ("skin", "extended") else "-extended")
        if mode != "pbr" and reference in summary:
            stats["relative_to"] = reference
            for field in ("cpu_ms", "gpu_ms"):
                stats["delta_" + field] = {p: v - summary[reference][field][p]
                                          for p, v in stats[field].items()}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", type=Path, nargs="+")
    parser.add_argument("--require-zero", action="store_true",
                        help="fail on missing counters, overflow or allocation/free events")
    args = parser.parse_args()
    failed = []
    for directory in args.directories:
        data = summarize(json.loads((directory / "benchmark.json").read_bytes()))
        (directory / "summary.json").write_text(
            json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf8")
        print(directory.name, data["device"]["device"], data["extent"], data["technique"])
        print("case                       CPU p50     GPU p50  p95    p99    max     wall ms  zero")
        for case, row in data["cases"].items():
            zero = row["memory"] and row["memory"]["allocation_free"]
            if not zero:
                failed.append((directory.name, case))
            gpu = " ".join(f"{x:6.3f}" for x in row["gpu_ms"].values())
            print(f"{case:24} {row['cpu_ms']['p50']:9.3f}    {gpu}  {row['wall_ms']:7.3f}  {zero}")
    if args.require_zero and failed:
        raise SystemExit(f"missing or nonzero allocation counters: {failed}")


if __name__ == "__main__":
    main()
