"""Versioned frame reports. Timestamps within a session use integer nanoseconds."""

from collections import Counter, defaultdict
from contextlib import closing
import shutil
import bisect
import json
import math
import sqlite3
import statistics


def ms(ns):
    return None if ns is None else round(ns / 1e6, 5)


def stats(values):
    samples = sorted(x for x in values if x is not None)
    if not samples:
        return None
    return {
        "n": len(samples),
        "mean": ms(statistics.mean(samples)),
        **{f"p{k}": ms(samples[math.ceil(len(samples) * k / 100) - 1]) for k in (50, 95, 99)},
        "max": ms(samples[-1]),
    }


def alignment(clock, sample, host_ns):
    """Interpolate adjacent QPC readings. Subtract integer ticks *before* scaling."""
    if "ticks" not in sample or len(clock["anchors"]) < 2:
        return None
    if not 1 <= sample["bits"] <= 64:
        return None
    period, wrap = sample["period"], 1 << sample["bits"]
    if period <= 0 or not math.isfinite(period) or clock["frequency"] <= 0:
        return None
    anchors = clock["anchors"]
    times = [round((a["qpc"] - clock["origin_qpc"]) * 1e9 / clock["frequency"]) for a in anchors]
    # Select by host neighborhood, then require that this *GPU* start falls
    # inside the pair. It can be after the presentation API has returned.
    if any(left >= right for left, right in zip(times, times[1:])):
        return None
    middle = bisect.bisect_left(times, host_ns)
    for i in (middle, middle + 1, middle - 1):
        if not 0 < i < len(times):
            continue
        a, b = anchors[i - 1 : i + 1]
        dt = times[i] - times[i - 1]
        dg = (b["gpu"] - a["gpu"]) % wrap
        offset = (sample["ticks"][0] - a["gpu"]) % wrap
        if not (0 < dt < wrap * period / 2 and 0 <= offset <= dg and dg > 0):
            continue
        drift = abs(dt - dg * period)
        uncertainty = max(p["deviation_ns"] or p["call_ns"] for p in (a, b)) + clock["origin_bound_ns"]
        if drift + uncertainty > 250_000:
            continue
        start = times[i - 1] + round(dt * offset / dg)
        return {"start": start, "drift_ns": round(drift), "uncertainty_ns": uncertainty}
    return None


def annotate(row, clock):
    spans = row["spans"]
    wall = row["end"] - row["start"]
    if wall <= 0:
        raise ValueError("Expected positive presentation interval")
    # Only disjoint top-level intervals count towards the accounted wall time.
    row["unclassified_ns"] = max(
        0, wall - sum(spans.get(key, {}).get("ns", 0) for key in ("input", "update", "draw", "yield", "frame_pacing"))
    )
    for draw in row["submissions"]:
        graph = draw["gpu"]
        graph["alignment"] = alignment(clock, graph, row["end"])
        if draw["present"]:
            gpu = draw["present"]["gpu"]
            gpu["alignment"] = alignment(clock, gpu, row["end"])


def import_report(source, folder, label, api, warmup, vsync, present_mode=None, max_fps=None):
    """Index a FrameReport from any WindowGame without starting the application."""
    with source.open("rb") as stream:
        header = json.loads(stream.readline())
        count = sum(1 for _ in stream)
    if header.get("version") != 1 or "clock" not in header or not 0 <= warmup < count <= 36_000:
        raise ValueError("Expected a complete v1 FrameReport with 1..36000 frames and a valid warmup")
    folder.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(source, folder / "frames.ndjson")
    index(
        folder,
        dict(
            schema=1,
            preset=label,
            api=api,
            mode="frame",
            cpu="unknown",
            warmup=warmup,
            frames=count,
            vsync=vsync if present_mode is None else present_mode != "immediate",
            present_mode=present_mode,
            max_fps=max_fps,
            commit="external",
            dirty=False,
            source=str(source.resolve()),
        ),
    )
    return summary(folder)


def index(folder, meta):
    baseline = meta["mode"] == "baseline"
    with closing(sqlite3.connect(folder / "frames.sqlite")) as db:
        db.executescript(
            """
            CREATE TABLE samples(frame INTEGER PRIMARY KEY, ns INTEGER, gpu INTEGER, data TEXT);
            CREATE INDEX slow ON samples(ns DESC, frame);
        """
        )
        with (folder / ("intervals.json" if baseline else "frames.ndjson")).open(
            encoding="utf8"
        ) as stream:
            if baseline:
                ticks = 0

                def intervals():
                    nonlocal ticks
                    for i, value in enumerate(json.load(stream), 1):
                        start = ticks
                        ticks += round(value * 1e6)
                        yield dict(frame=i, start=start, end=ticks, spans={}, counters={}, submissions=[])

                records = intervals()
            else:
                header = json.loads(stream.readline())
                if header["version"] != 1:
                    raise ValueError("Unsupported frame format")
                meta["clock"] = header["clock"]
                records = map(json.loads, stream)
            previous = None
            count = 0
            for count, row in enumerate(records, 1):
                if row["frame"] != count or (previous is not None and abs(row["start"] - previous) > 1):
                    raise ValueError("Discontinuous frame sequence")
                previous = row["end"]
                gpu = None
                if not baseline:
                    annotate(row, meta["clock"])
                    accepted = [d for d in row["submissions"] if d["outcome"] == "presented"]
                    if (
                        len(accepted) != 1
                        or not accepted[0]["present"]
                        or accepted[0] is not row["submissions"][-1]
                    ):
                        raise ValueError("Missing or ambiguous accepted graph")
                    gpu = accepted[0]["gpu"].get("ns")
                db.execute(
                    "INSERT INTO samples VALUES(?,?,?,?)",
                    (
                        count,
                        row["end"] - row["start"],
                        gpu,
                        json.dumps(row, separators=(",", ":"), allow_nan=False),
                    ),
                )
            if count != meta["frames"]:
                raise ValueError(f"Expected {meta['frames']} frames, got {count}")
        db.commit()
    result = aggregate(folder, meta)
    (folder / "summary.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2), encoding="utf8"
    )
    (folder / "manifest.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf8")


def read(folder, name="manifest.json"):
    return json.loads((folder / name).read_bytes())


def database(path):
    return sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)


def rows(folder, start, end):
    with closing(database(folder / "frames.sqlite")) as db:
        for (value,) in db.execute(
            "SELECT data FROM samples WHERE frame BETWEEN ? AND ? ORDER BY frame", (start, end)
        ):
            yield json.loads(value)


def durations(folder, start):
    """Fetch only plotted values. A long capture may include millions of pass timings."""
    with closing(database(folder / "frames.sqlite")) as db:
        return db.execute(
            "SELECT ns, gpu FROM samples WHERE frame>=? ORDER BY frame", (start,)
        ).fetchall()


def aggregate(folder, meta):
    preparation = []
    intervals, aligned, retries, passes, phases = [], 0, 0, defaultdict(list), defaultdict(list)
    graph_times, errors, drift = [], [], []
    present_times, present_aligned, retry_reasons = [], 0, Counter()
    processors = {"update": Counter(), "presented": Counter()}
    focus = Counter()
    for row in rows(folder, meta["warmup"] + 1, meta["frames"]):
        intervals.append(row["end"] - row["start"])
        for boundary, counts in processors.items():
            number = row["counters"].get("cpu." + boundary)
            if number is not None:
                counts[str(number)] += 1
        if "window.focused" in row["counters"]:
            focus["focused" if row["counters"]["window.focused"] else "unfocused"] += 1
        retries += row["counters"].get("retries", 0)
        retry_reasons.update({k: v for k, v in row["counters"].items() if k.startswith("retry.")})
        for key, item in row["spans"].items():
            phases[key].append(item["ns"])
        # Non-overlapping host phases include the join; never add nested
        # worker time or sum separate percentiles.
        spans = row["spans"]
        stages = ("scene", "graph_build", "compile")
        if all(key in spans for key in stages):
            preparation.append(sum(spans[key]["ns"] for key in stages))
        for draw in row["submissions"]:
            if draw["outcome"] != "presented":
                continue
            graph = draw["gpu"]
            graph_times.append(graph.get("ns"))
            if match := graph.get("alignment"):
                aligned += 1
                errors.append(match["uncertainty_ns"])
                drift.append(match["drift_ns"])
            # Repeated passes belong to one frame. Never add nested CPU markers.
            total = Counter()
            for name, item in draw["passes"]:
                if "ns" in item:
                    total[name] += item["ns"]
            for key, value in total.items():
                passes[key].append(value)
            for key, value in draw["cpu_ns"].items():
                phases["native." + key].append(value)
            if draw["present"]:
                display = draw["present"]["gpu"]
                present_times.append(display.get("ns"))
                present_aligned += int(bool(display.get("alignment")))
                for key, value in draw["present"]["cpu_ns"].items():
                    phases["display." + key].append(value)
    cpu = meta.get("cpu_time")
    # The two readings cover all measured frames. Per-frame elapsed zones
    # include preemption and blocking, and can overlap across nesting levels.
    cpu_time_ms = {k: ms(cpu[k + "_ns"] / cpu["frames"]) for k in ("thread", "process")} if cpu else None
    return dict(
        cpu_time_ms_per_frame=cpu_time_ms,
        render_preparation_ms=stats(preparation),
        processor_samples=processors if any(processors.values()) else None,
        window_focus=focus or None,
        fps=round(len(intervals) * 1e9 / sum(intervals), 2),
        interval_ms=stats(intervals),
        over_budget=sum(v * 60 > 10**9 for v in intervals),
        over_25ms=sum(v > 25_000_000 for v in intervals),
        gpu_ms=stats(graph_times),
        gpu_present_ms=stats(present_times),
        present_aligned=present_aligned,
        retry_reasons=dict(retry_reasons),
        aligned=aligned,
        worst_anchor_ns=max(errors, default=None),
        worst_drift_ns=max(drift, default=None),
        retries=retries if graph_times else None,
        cpu_ms={k: stats(v) for k, v in phases.items()},
        passes_ms={k: stats(v) for k, v in passes.items()},
    )


def slow(folder, top=5):
    meta = read(folder)
    with closing(database(folder / "frames.sqlite")) as db:
        return [
            dict(frame=f, ms=ms(wall), gpu_ms=ms(gpu))
            for f, wall, gpu in db.execute(
                "SELECT frame,ns,gpu FROM samples WHERE frame>? ORDER BY ns DESC,frame LIMIT ?",
                (meta["warmup"], top),
            )
        ]


def summary(folder, full=False):
    meta = read(folder)
    if meta["schema"] != 1:
        raise ValueError("Unsupported capture version")
    data = read(folder, "summary.json")
    for key in ("cpu_ms", "passes_ms"):
        if not full:
            data[key] = {
                k: v["mean"] for k, v in sorted(data[key].items(), key=lambda p: -p[1]["mean"])[:5]
            }
    return {
        "run": str(folder),
        **{k: meta[k] for k in ("preset", "api", "cpu", "mode", "vsync", "warmup")},
        "present_mode": meta.get("present_mode"),
        "max_fps": meta.get("max_fps"),
        "frame_thread": meta.get("frame_thread"),
        "render_threads": meta.get("render_threads"),
        **data,
        "slowest": slow(folder, 3),
    }


def zones(folder, frame, top=8, thread=None):
    meta = read(folder)
    if meta["mode"] != "tracy" or not 1 <= frame <= meta["frames"]:
        raise ValueError("Choose a frame in a Tracy recording")
    with closing(database(folder / "native/zones.sqlite")) as db:
        if thread is not None:
            start, end = db.execute("SELECT start,end FROM frames WHERE id=?", (frame - 1,)).fetchone()
            return [
                dict(
                    thread=tid,
                    name=name,
                    source=f"{file}:{line}",
                    calls=count,
                    inclusive_ms=ms(inc),
                    self_ms=ms(own),
                )
                for tid, name, file, line, count, inc, own in db.execute(
                    """
                  SELECT z.thread,s.name,s.file,s.line,count(*),sum(z.duration),sum(z.self_ns)
                  FROM zones z JOIN sources s ON s.id=z.source_id
                  WHERE z.in_roi=1 AND z.start>=? AND z.start<? AND z.start+z.duration<=?
                   AND (?='all' OR z.thread=?)
                  GROUP BY z.thread,z.source_id ORDER BY sum(z.self_ns) DESC LIMIT ?""",
                    (start, end, end, thread, thread, top),
                )
            ]

        return [
            dict(name=name, source=f"{file}:{line}", calls=count, inclusive_ms=ms(inc), self_ms=ms(own))
            for name, file, line, count, inc, own in db.execute(
                """
            SELECT s.name,s.file,s.line,c.calls,c.inclusive,c.self_ns FROM costs c JOIN sources s ON s.id=c.source_id
            WHERE c.frame_id=? ORDER BY c.self_ns DESC LIMIT ?""",
                (frame - 1, top),
            )
        ]


def callers(folder, name, top):
    """Whole-capture relationships. Don't infer per-frame parents from aggregates."""
    if read(folder)["mode"] != "tracy":
        raise ValueError("Call edges require a Tracy recording")
    with closing(database(folder / "native/zones.sqlite")) as db:
        return [
            dict(parent=p, child=c, calls=n, parent_at=f"{pf}:{pl}", child_at=f"{cf}:{cl}")
            for p, c, n, pf, pl, cf, cl in db.execute(
                """
            SELECT p.name,c.name,e.calls,p.file,p.line,c.file,c.line FROM edges e
            JOIN sources p ON p.id=e.parent JOIN sources c ON c.id=e.child
            WHERE c.name=? OR p.name=? ORDER BY e.calls DESC LIMIT ?""",
                (name, name, top),
            )
        ]


def details(folder, frame, around, full=False):
    meta = read(folder)
    if not 1 <= frame <= meta["frames"]:
        raise ValueError("Frame outside recording")
    result = []
    for row in rows(folder, frame - around, frame + around):
        if full:
            result.append(row)
            continue
        info = dict(
            frame=row["frame"],
            interval_ms=ms(row["end"] - row["start"]),
            unclassified_ms=ms(row.get("unclassified_ns")),
            counters=row["counters"],
            cpu_ms={k: ms(v["ns"]) for k, v in row["spans"].items()},
        )
        if row["submissions"]:
            draw = next(d for d in row["submissions"] if d["outcome"] == "presented")
            totals = Counter()
            for name, sample in draw["passes"]:
                if "ns" in sample:
                    totals[name] += sample["ns"]
            timing = draw["gpu"]["alignment"]
            info.update(
                passes_ms={k: ms(v) for k, v in totals.most_common(8)},
                gpu_start_from_frame_ms=ms(timing["start"] - row["start"]) if timing else None,
                gpu_present_ms=ms(draw["present"]["gpu"].get("ns")),
                graph=draw["graph"],
                submission=draw["submission"],
                draws=draw["draws"],
                gpu_ms=ms(draw["gpu"].get("ns")),
                gpu_aligned=bool(draw["gpu"]["alignment"]),
                native_ms={k: ms(v) for k, v in draw["cpu_ns"].items()},
                presentation_ms={k: ms(v) for k, v in draw["present"]["cpu_ns"].items()},
            )
        if meta["mode"] == "tracy":
            info["zones"] = zones(folder, row["frame"])
        result.append(info)
    return result


def compare(before, after):
    a, b = read(before), read(after)
    differences = {
        key: [a.get(key), b.get(key)]
        for key in (
            "preset",
            "api",
            "mode",
            "frames",
            "warmup",
            "vsync",
            "present_mode",
            "max_fps",
            "cpu",
            "frame_thread",
            "render_threads",
            "assets",
            "input_sha256",
            "game_args",
            "adapters",
            "stall_at",
            "memory",
            "os",
        )
        if a.get(key) != b.get(key)
    }
    left, right = read(before, "summary.json"), read(after, "summary.json")
    keys = ("mean", "p95", "p99", "max")
    result = {
        "conditions_changed": differences,
        "fps": [left["fps"], right["fps"]],
        "interval_ms": {k: [left["interval_ms"][k], right["interval_ms"][k]] for k in keys},
        "over_budget": [left["over_budget"], right["over_budget"]],
    }
    if all(s.get("cpu_time_ms_per_frame") for s in (left, right)):
        result["cpu_time_ms_per_frame"] = {
            key: [s["cpu_time_ms_per_frame"][key] for s in (left, right)] for key in ("thread", "process")
        }
        result["cpu_time_ms_change"] = {
            k: round(b - a, 5) for k, (a, b) in result["cpu_time_ms_per_frame"].items()
        }
    if left.get("render_preparation_ms") and right.get("render_preparation_ms"):
        result["render_preparation_ms"] = {
            k: [left["render_preparation_ms"][k], right["render_preparation_ms"][k]]
            for k in ("mean", "p50", "p95", "p99")
        }
    if left["gpu_ms"] and right["gpu_ms"]:
        result["gpu_ms"] = {k: [left["gpu_ms"][k], right["gpu_ms"][k]] for k in keys}
    for field in ("cpu_ms", "passes_ms"):
        delta = {
            k: round(right[field][k]["mean"] - left[field][k]["mean"], 5)
            for k in sorted(left[field].keys() & right[field].keys())
        }
        result[field + "_change"] = dict(sorted(delta.items(), key=lambda kv: -abs(kv[1]))[:10])
    return result
