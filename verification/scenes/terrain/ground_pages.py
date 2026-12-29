"""Pool matched Terrain Lab captures, including offscreen VT and geometry transfers."""
import argparse
import json
from collections import Counter
from pathlib import Path
from statistics import mean, median

from terrain_passes import (AO_PASSES, ATLAS, FOLIAGE_PREFIX, MARK, SSR_PASSES,
                            foliage_paths, frame_passes, raster_time)


def samples(path, warmup, through=None):
    if through is not None and through <= warmup:
        raise ValueError("last frame must follow warmup")
    with path.open(encoding="utf-8") as stream:
        next(stream)  # Clock anchors.
        for index, line in enumerate(stream, 1):
            row = json.loads(line)
            if row["frame"] != index:
                raise ValueError(f"{path}: missing frame {index}")
            if index <= warmup:
                continue
            draws = row["submissions"]
            if len(draws) != 1 or draws[0]["outcome"] != "presented":
                raise ValueError(f"{path}: expected one presented graph at {index}")
            draw = draws[0]
            opaque = sum(t["ns"] for label, t in draw["passes"] if label == "scene_opaque")
            # Match per-path counts even when views have identical pass labels.
            counters = {k.removeprefix("ground_vt."): v for k, v in row["counters"].items()
                        if k.startswith(("ground_vt.", "woodland.", FOLIAGE_PREFIX))}
            requested = counters.get("requests", 0)
            if not (0 <= counters.get("hits", 0) <= requested
                    and 0 <= counters.get("blocked_requests", 0) <= requested):
                raise ValueError(f"{path}: inconsistent VT demand at {index}")
            # A missing timestamp for a submitted batch cannot be counted as zero.
            submitted = counters.get("submissions", 0)
            if (not opaque or submitted != int("gpu_ns" in counters)
                    or (not submitted and (counters.get("transfer_bytes", 0)
                                            or counters.get("source_bytes", 0)))):
                raise ValueError(f"{path}: incomplete GPU timing at {index}")
            batch = counters.pop("gpu_ns", 0)
            sector = {k.removeprefix("terrain_stream."): v for k, v in row["counters"].items()
                      if k.startswith("terrain_stream.")}
            sent = sector.get("submissions", 0)
            if (sent != int("gpu_ns" in sector)
                    or (not sent and sector.get("transfer_bytes", 0))):
                raise ValueError(f"{path}: incomplete sector GPU timing at {index}")
            meshes = sector.pop("gpu_ns", 0)
            counters.update({f"sector_{k}": v for k, v in sector.items()
                             if k in ("submissions", "transfer_bytes")})
            graph = draw["gpu"]["ns"]
            display = draw["present"]["gpu"]["ns"]
            times = dict(scene_opaque=opaque, graph=graph, ground_vt=batch, present=display,
                         terrain_stream=meshes, combined_gpu=graph + batch + meshes + display,
                         interval=row["end"] - row["start"])
            for stage in ("graph_build", "compile", "ground_vt", "terrain_stream", "terrain_woodland", "submit"):
                times[f"{stage}_cpu"] = row["spans"].get(stage, {}).get("ns", 0)
            for stage, ns in draw["cpu_ns"].items():
                times[f"draw_{stage}_cpu"] = ns
            yield times, counters, draw
            if index == through:
                return
    if through is not None:
        raise ValueError(f"{path}: missing requested end frame {through}")


def breakdown(times, draw):
    groups, passes = frame_passes((label, interval["ns"]) for label, interval in draw["passes"])
    groups["other"] += times["graph"] - sum(passes.values())
    for field in ("ground_vt", "terrain_stream", "present"):
        groups[field] = times[field]
    groups["combined_gpu"] = times["combined_gpu"]
    return groups, passes


def compare(left, right, warmup, limit, through=None):
    """Match work before filtering. A long interval removes both sides of a pair."""
    groups, passes = [], Counter()
    count = 0
    for a, b in zip(left, right, strict=True):
        start = count
        for first, second in zip(samples(a, warmup, through), samples(b, warmup, through), strict=True):
            count += 1
            ta, ca, da = first
            tb, cb, db = second
            if (ca != cb or da["draws"] != db["draws"] or
                    [k for k, _ in da["passes"]] != [k for k, _ in db["passes"]]):
                raise ValueError(f"{a} vs {b}: different work at frame {warmup + count - start}")
            if limit is not None and max(ta["interval"], tb["interval"]) >= limit * 1e6:
                continue
            ga, pa = breakdown(ta, da)
            gb, pb = breakdown(tb, db)
            groups.append((ga, gb))
            for key in pa:
                # Use all retained frames as the denominator, including absent passes.
                passes[key] += pb[key] - pa[key]
        if count == start:
            raise ValueError(f"{a} vs {b}: empty capture after warmup")
    used = len(groups)
    if not used:
        raise ValueError("no matched frames within the interval limit")

    def report(key):
        a = [x[key] for x, _ in groups]
        b = [y[key] for _, y in groups]
        delta = [y - x for x, y in zip(a, b)]
        return dict(left_mean=mean(a) / 1e6, right_mean=mean(b) / 1e6,
                    mean_delta=mean(delta) / 1e6, median_delta=median(delta) / 1e6)

    keys = sorted({k for a, _ in groups for k in a})
    return dict(pairs=count, retained=used,
                ms={k: report(k) for k in keys},
                pass_mean_delta_ms={k: ns / used / 1e6 for k, ns in passes.items()})


def summarize(paths, warmup, through=None):
    intervals, totals, events = {}, Counter(), {}
    over_60hz = draws = 0
    count = None
    for path in paths:
        n = 0
        for times, counters, draw in samples(path, warmup, through):
            # Sum repeated reductions before taking percentiles. A disabled
            # effect contributes zero to that frame, including in the total.
            groups, passes = breakdown(times, draw)
            for key in ("depth", "foliage", "shadows", "temporal", "water_layer"):
                times[key] = groups[key]
            times["raster"] = raster_time(groups)
            times["shadow_requests"] = passes[MARK]
            times["shadow_atlas"] = passes[ATLAS]
            times["meadow_motion"] = passes["meadow motion"]
            over_60hz += times["combined_gpu"] * 60 > 1_000_000_000
            times["ao"] = sum(passes[name] for name in AO_PASSES)
            times["ssr"] = sum(passes[name] for name in SSR_PASSES)
            times["ao_ssr"] = times["ao"] + times["ssr"]
            n += 1
            draws += draw["draws"]
            totals.update(counters)
            # Report absolute issue frames. A pause in generation need
            # not mean publication or a pending tile upload has finished.
            for key in ("generated", "published", "source_bytes", "blocked_requests", "submissions",
                        "sector_submissions"):
                if counters.get(key, 0):
                    frame = warmup + n
                    event = events.setdefault(key, dict(first=frame, last=frame))
                    event["first"] = min(event["first"], frame)
                    event["last"] = max(event["last"], frame)
            for name, ns in times.items():
                intervals.setdefault(name, []).append(ns / 1e6)
        if not n or count not in (None, n):
            raise ValueError(f"{path}: empty or mismatched frame count")
        count = n

    def report(values):
        values.sort()
        p95 = values[(95 * len(values) - 1) // 100]
        p99 = values[(99 * len(values) - 1) // 100]
        # Keep the half-nanosecond in even-sized samples until the final comparison.
        return dict(median=round(median(values), 7), p95=round(p95, 6), p99=round(p99, 6),
                    max=round(values[-1], 6), mean=round(mean(values), 7))

    requests = totals["requests"]
    counters = {k: v for k, v in totals.items() if not k.startswith((FOLIAGE_PREFIX, "woodland."))}
    woodland = {k.removeprefix("woodland."): v for k, v in totals.items() if k.startswith("woodland.")}
    return dict(frames=count * len(paths), over_60hz=over_60hz, counters=counters, events=events,
                foliage_paths=foliage_paths(totals), woodland=woodland, draws=draws,
                hit_rate=totals["hits"] / requests if requests else None,
                ms={key: report(values) for key, values in intervals.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", nargs="+", type=Path, help="same API, mode and camera route")
    parser.add_argument("--warmup", type=int, default=60, help="frames to discard per capture")
    parser.add_argument("--through", type=int, help="last frame to include per capture (one-based)")
    parser.add_argument("--against", nargs="+", type=Path, help="compare paired captures, second minus first")
    parser.add_argument("--interval-under-ms", type=float, help="keep pairs with both presentation intervals below this limit")
    args = parser.parse_args()
    if args.warmup < 0:
        parser.error("warmup must be non-negative")
    if args.through is not None and args.through <= args.warmup:
        parser.error("--through must be greater than --warmup")
    limit = args.interval_under_ms
    if limit is not None and (not args.against or not 0 < limit < float("inf")):
        parser.error("--interval-under-ms requires --against and a positive finite limit")
    if args.against:
        data = compare(args.captures, args.against, args.warmup, limit, args.through)
    else:
        data = summarize(args.captures, args.warmup, args.through)
    print(json.dumps(data, indent=2))
