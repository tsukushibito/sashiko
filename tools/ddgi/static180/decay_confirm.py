"""Confirm visually selected decay schedules, full receiver freeze, and wake-up."""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

from boundary import read_hdr
from decay_capture import capture, run_root
from decay_screen import (
    REFERENCE,
    SECONDS,
    blind_order,
    encode,
    paired,
    pixels,
    reference,
    verified_root,
)
from flicker_study import VIEWS, masks
from run import Y, digest, inputs, write_json

SEEDS = (73, 91, 113)


def exact_hold(dest, first):
    initial = pixels(dest, first)
    peak, first_change, location = 0, None, None
    for i in range(first + 1, first + 600):
        rgb = pixels(dest, i)
        delta = np.abs(rgb.astype(np.int16) - initial)
        high = int(delta.max())
        if high and first_change is None:
            first_change = i
        if high > peak:
            peak = high
            y, x, channel = np.unravel_index(delta.argmax(), delta.shape)
            location = [int(x), int(y), int(channel), i]
    return dict(
        first_frame=first,
        frames=600,
        peak=peak,
        first_change=first_change,
        location=location,
    )


def save_ratings(folder, ratings):
    dest = folder / "ratings.json"
    if dest.exists() and json.loads(dest.read_bytes()) != ratings:
        raise ValueError(f"preserve original ratings: {dest}")
    write_json(dest, ratings)


def select(root, ratings):
    fine = root / "refine"
    fine_keys = json.loads((fine / "private-key.json").read_bytes())
    coarse = json.loads((root / "screen/ratings.json").read_bytes())
    expected = {f"{v}-{n}" for v in VIEWS for n in range(1, len(fine_keys[v]) + 1)}
    if set(ratings) != expected:
        raise ValueError("one time or null required for every refinement clip")
    for v in VIEWS:
        for n, i in enumerate(fine_keys[v], 1):
            high = coarse[f"{v}-{i}"]
            low = max((s for s in SECONDS if s < high), default=0)
            t = ratings[f"{v}-{n}"]
            if t is not None and (type(t) is not int or not low < t <= high):
                raise ValueError("time outside the refinement clip")
    save_ratings(fine, ratings)
    modes = json.loads((root / "screen/private-key.json").read_bytes())
    times = {
        v: {modes[v][i - 1]: ratings[f"{v}-{n}"] for n, i in enumerate(fine_keys[v], 1)}
        for v in VIEWS
    }
    finalists = []
    for group in ((1, 2, 3), (4, 5, 6)):
        valid = [
            (max(times[v][m] for v in VIEWS), m)
            for m in group
            if all(times[v].get(m) is not None for v in VIEWS)
        ]
        if valid:
            fastest = min(t for t, m in valid)
            finalists.extend((m, t) for t, m in valid if t == fastest)
    return finalists


def wake(dest, view, seed, mode, seconds, oracle):
    duration = seconds * 60
    # The panel changes only after the receiver has been frozen for 60 frames.
    off = 180 + duration + 60
    on = off + duration + 60
    end = on + duration + 60
    frames = sorted({*range(off - 12, off), *range(off, end, 6), end - 1})
    capture(
        dest,
        view,
        seed,
        mode,
        180,
        end,
        frames,
        duration=duration,
        scope=2,
        off=off,
        on=on,
        oracle=oracle,
        indirect=True,
    )
    stats = np.stack(
        [np.fromfile(dest / f"status-{i}.bin", "<u4") for i in range(180, end)]
    )
    regions = masks(view)
    series = {name: [] for name in regions}
    for i in frames:
        image = read_hdr(dest, i)
        for name, mask in regions.items():
            series[name].append(float((image[mask] @ Y).mean()))
    dark = json.loads((REFERENCE / f"dark-{view}/verified.json").read_bytes())[
        "regions"
    ]
    result = {}
    for event, next_event, name in ((off, on, "off"), (on, end, "on")):
        events = np.arange(event, next_event)
        change = events[stats[events - 180, 0] >= event]
        published = events[stats[events - 180, 8] == events + 1]
        refrozen = events[
            (stats[events - 180, 0] == event)
            & (events - event >= duration)
            & (stats[events - 180, 8] < events + 1)
        ]
        by_region = {}
        for region, values in series.items():
            lit = float(np.mean(values[:12]))
            unlit = float(np.mean(dark[region]))
            if lit <= unlit:
                raise ValueError("indirect lighting step has no contrast")
            target = (
                (unlit + 0.1 * (lit - unlit))
                if name == "off"
                else (lit - 0.1 * (lit - unlit))
            )
            crossed = [
                i
                for i, v in zip(frames, values)
                if event <= i < next_event
                and (v <= target if name == "off" else v >= target)
            ]
            by_region[region] = dict(
                t90_seconds=(crossed[0] - event + 1) / 60 if crossed else None,
                lit=lit,
                dark=unlit,
                target=target,
            )
        result[name] = dict(
            frame=event,
            detected=int(change[0]) if change.size else None,
            first_published=int(published[0]) if published.size else None,
            refrozen=int(refrozen[0]) if refrozen.size else None,
            regions=by_region,
        )
    write_json(
        dest / "response.json",
        dict(events=result, frames=frames, indirect=series, oracle=oracle),
    )
    return result


def confirm(root, ratings):
    finalists = select(root, ratings)
    base = root / "confirmation"
    clips = base / "clips"
    clips.mkdir(parents=True, exist_ok=True)
    cases = [[mode, t, seed] for mode, t in finalists for seed in SEEDS]
    orders = blind_order(base, {v: cases for v in VIEWS})
    report = {}
    for v in VIEWS:
        cycles, _ = inputs(v)
        for n, (mode, t, seed) in enumerate(orders[v], 1):
            label = f"{v}-{n}"
            dest = base / label
            ref, _ = reference(v, seed)
            result = {}
            for name, start, scope in (
                ("light", 180, 1),
                ("warm", 180, 2),
                ("startup", 0, 2),
            ):
                first = start + t * 60
                frames = range(
                    0 if name == "startup" else max(start, first - 60), first + 600
                )
                folder = dest / name
                cap = capture(
                    folder,
                    v,
                    seed,
                    mode,
                    start,
                    first + 600,
                    frames,
                    duration=t * 60,
                    scope=scope,
                )
                result[name] = exact_hold(folder, first)
                result[name]["gpu_ms_median"] = cap["instrumented_gpu_ms_median"]
                result[name]["rays"] = cap["rays"]
                image = read_hdr(folder, first)
                result[name]["normalized_rgb_error"] = float(
                    abs(image - cycles).sum() / abs(cycles).sum()
                )
                if scope == 2:
                    media = clips / f"{label}-{name}.mp4"
                    encode(
                        media,
                        (Image.fromarray(pixels(folder, i)) for i in frames),
                        len(frames),
                    )
                    result[name]["mp4"] = digest(media)
                    paired(ref, pixels(folder, first), "frozen").save(
                        clips / f"{label}-{name}.png"
                    )
            for oracle in (False, True):
                name = "oracle" if oracle else "detector"
                result[name] = wake(dest / name, v, seed, mode, t, oracle)
            # Relit shaded appearance after the same sequence as the indirect T90 run.
            off = 180 + t * 60 + 60
            on = off + t * 60 + 60
            first = on + t * 60
            folder = dest / "relit"
            frames = range(first - 60, first + 600)
            capture(
                folder,
                v,
                seed,
                mode,
                180,
                first + 600,
                frames,
                duration=t * 60,
                scope=2,
                off=off,
                on=on,
            )
            result["relit"] = exact_hold(folder, first)
            encode(
                clips / f"{label}-relit.mp4",
                (Image.fromarray(pixels(folder, i)) for i in frames),
                len(frames),
            )
            paired(ref, pixels(folder, first), "relit, frozen").save(
                clips / f"{label}-relit.png"
            )
            report[label] = dict(mode=mode, seconds=t, seed=seed, results=result)
            write_json(base / "results.json", report)
    if not cases:
        write_json(base / "results.json", {})
    print(clips, flush=True)


def verdict(root, ratings):
    base = root / "confirmation"
    report = json.loads((base / "results.json").read_bytes())
    if set(ratings) != set(report) or any(
        type(v) is not bool for v in ratings.values()
    ):
        raise ValueError(
            "one joint visual pass/fail required for each warm/startup/relit set"
        )
    save_ratings(base, ratings)
    decisions = {}
    for label, record in report.items():
        r = record["results"]
        values = [
            roi["t90_seconds"]
            for event in r["detector"].values()
            for roi in event["regions"].values()
        ]
        ok = ratings[label] and all(
            r[k]["peak"] == 0 for k in ("warm", "startup", "relit")
        )
        ok = (
            ok
            and all(
                e[k] is not None
                for e in r["detector"].values()
                for k in ("detected", "first_published", "refrozen")
            )
            and all(t is not None for t in values)
        )
        decisions[label] = dict(
            visual=ratings[label],
            passed=ok,
            mode=record["mode"],
            seconds=record["seconds"],
            worst_t90=max(values) if all(t is not None for t in values) else None,
        )
    qualified = []
    for mode in sorted({d["mode"] for d in decisions.values()}):
        cases = [d for d in decisions.values() if d["mode"] == mode]
        if len(cases) == 6 and all(d["passed"] for d in cases):
            qualified.append(
                [
                    max(d["seconds"] for d in cases),
                    max(d["worst_t90"] for d in cases),
                    mode,
                ]
            )
    write_json(
        base / "verdict.json", dict(individual=decisions, ranking=sorted(qualified))
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--confirm", type=Path, metavar="FINE_RATINGS")
    action.add_argument("--verdict", type=Path, metavar="FINAL_RATINGS")
    action.add_argument(
        "--smoke",
        action="store_true",
        help="Measure receiver freeze and both wake paths on the courtyard",
    )
    parser.add_argument("--root", type=Path)
    args = parser.parse_args()
    root = verified_root(args.root) if args.root else run_root()
    if args.smoke:
        dest = root / "freeze-smoke"
        for mode, scope in ((2, 1), (2, 2), (5, 2)):
            folder = dest / f"mode-{mode}-scope-{scope}"
            capture(
                folder,
                "renderer",
                73,
                mode,
                180,
                840,
                range(240, 840),
                duration=60,
                scope=scope,
            )
            hold = exact_hold(folder, 240)
            write_json(folder / "hold.json", hold)
            if scope == 2 and hold["peak"]:
                raise ValueError(f"receiver freeze changed display RGB: {hold}")
        for oracle in (False, True):
            events = wake(dest / f"wake-{int(oracle)}", "renderer", 73, 5, 1, oracle)
            if any(
                e[k] is None
                for e in events.values()
                for k in ("detected", "first_published", "refrozen")
            ):
                raise ValueError(f"wake failed: {events}")
    else:
        ratings = json.loads((args.confirm or args.verdict).read_bytes())
        (confirm if args.confirm else verdict)(root, ratings)
