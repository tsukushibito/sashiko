"""Check ten seconds of fixed rain and compare matched 30/60/120 Hz surveys."""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

from check import require
from check_ground import KEYS, PARTS, survey


MORNING = (9 * 60 + 45) * 60 * 60_000  # 09:45 on the environment clock.


def compare_storm(before, after):
    """A localized change to streaks need not shift the mean of the entire valley."""
    old, prior = survey(before)
    new, rows = survey(after)
    same = ("scene", "camera", "extent", "warmup", "ssr", "shadows", "auto_exposure")
    require(new["shadows"] == "Vsm" and all(new[k] == old[k] for k in same),
            f"{after}: unmatched storm settings")
    require(len(prior) == len(rows) == 241, f"{after}: storm length")
    for a, b in zip(prior, rows):
        require(all(a[k] == b[k] for k in (*KEYS, "pool", "trail_depth", "foot_impacts")),
                f"{after}: changed trajectory, water or exposure at {b['n']}")
        require(b["rejected"] == 0, f"{after}: lost rain at {b['n']}")
    require((before / "audio.f32").read_bytes() == (after / "audio.f32").read_bytes(),
            f"{after}: audio timeline mismatch")
    changed = {}
    for n in (1, 96, 120, 168, 241):
        a, b = (np.asarray(Image.open(p / f"{n:03}.png"), dtype=np.int16) for p in (before, after))
        changed[n] = float((np.abs(a - b).max(axis=2) > 8).mean())
    require(changed[1] < 0.001 and changed[120] > max(0.001, 2 * changed[1]),
            f"{after}: dry scene changed or rain signal missing")
    return {"camera": new["camera"], "fraction_over_8": changed}


def load(folder):
    header, *rows = map(json.loads, (folder / "survey.ndjson").read_text(encoding="utf8").splitlines())
    hz = header["display_hz"]
    require(hz in (30, 60, 120) and header["steady"] and header["shadows"] == "Vsm"
            and header["objects"] == PARTS and not header["prop_groups"], f"{folder}: scene")
    require(len(rows) == hz * 10 and (folder / "audio.f32").stat().st_size == 600 * 800 * 8,
            f"{folder}: incomplete real-time observation")
    first = rows[0]
    constant = ("rain", "wind", "clock", "sun", "pool", "trail_depth")
    for n, row in enumerate(rows, 1):
        require(row["n"] == n and row["tick"] == (n * 60 + hz - 1) // hz, f"{folder}: clock {n}")
        require(all(row[k] == first[k] for k in constant), f"{folder}: changed forcing at {n}")
        require(row["rejected"] == 0 and abs(row["residual"]) < 1e-6, f"{folder}: loss at {n}")
    sample = np.asarray(Image.open(folder / f"{hz*5:03}.png"))
    require(list(sample.shape) == header["extent"][::-1] + [3] and sample.max() > sample.min(),
            f"{folder}: invalid capture")
    return header, rows


def rain_signal(folder):
    # Fixed Stream framing: distant hillside to the left, away from water and sky.
    # Use four pairs in the settled part of each run. The same signal also
    # contains residual lighting and reconstruction noise, measured at 0 mm/h.
    previous = None
    changes = []
    for n in (168, 210, 241, 300, 600):
        with Image.open(folder / f"{n:03}.png") as image:
            pixels = np.asarray(image.crop((40, 150, 540, 435)), dtype=np.int16)
        if previous is not None:
            changes.append((np.abs(pixels - previous).max(axis=2) > 8).mean())
        previous = pixels
    return float(np.mean(changes))


def check(inputs):
    fixed, rates, signal = {}, {}, {}
    reference = None
    for folder in inputs:
        h, rows = load(folder)
        hz, rate = h["display_hz"], rows[0]["rain"]
        key = (h["scene"], h["camera"], h["extent"], rows[0]["eye"], rows[0]["wind"],
               rows[0]["yaw"], rows[0]["pitch"], rows[0]["sky_lux"], rows[0]["direct_lux"],
               rows[0]["sun"], rows[0]["ev"], h["auto_exposure"])
        if reference is None:
            reference = key
        require(reference == key and not key[-1], f"{folder}: unmatched lighting or camera")
        require((rate, hz) not in fixed, f"{folder}: duplicate rate and frequency")
        fixed[rate, hz] = rows
        if hz == 60:
            steady = rows[120:]
            rates[rate] = [sum(s[k] for s in steady) / len(steady)
                           for k in ("volume_samples", "drops", "hits", "splashes", "secondary")]
            if h["camera"] == "Stream" and h["extent"] == [1920, 1080] and rows[0]["sun"] == MORNING:
                signal[rate] = rain_signal(folder)
    required = [0, 2, 8, 24, 50, 90]
    require(sorted(rates) == required and not any(rates[0]), "need six intensities including dry")
    for a, b in zip(required, required[1:]):
        require(all(y > x for x, y in zip(rates[a], rates[b])), f"density saturated at {b} mm/h")
        if signal:
            require(signal[b] > signal[a], f"visible rain signal did not increase at {b} mm/h")
    for (rate, hz), rows in fixed.items():
        if hz != 60:
            require((rate, 60) in fixed, f"missing 60 Hz control at {rate} mm/h")
            for row in rows:
                expected = fixed[rate, 60][row["tick"] - 1]
                require(all(row[k] == expected[k] for k in ("drops", "hits", "splashes", "secondary",
                                                             "rings", "rain_impacts", "volume_samples")),
                        f"presentation advanced weather at {rate} mm/h, {hz} Hz, frame {row['n']}")
    return {"averages": rates, "columns": ["GPU candidates", "airborne", "hits/tick", "sprays", "secondary"],
            "hillside_temporal_fraction_over_8": signal,
            "matched_hz": sorted({hz for _, hz in fixed})}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path, nargs="*")
    parser.add_argument("--compare", type=Path, nargs=2, metavar=("OLD", "NEW"), action="append",
                        help="compare a matched pair of full 241-frame scripted storms")
    args = parser.parse_args()
    if not args.inputs and not args.compare:
        parser.error("supply fixed-rate surveys or a --compare pair")
    result = check(args.inputs) if args.inputs else {}
    if args.compare:
        result["storms"] = [compare_storm(*pair) for pair in args.compare]
    print(json.dumps(result, indent=2))
