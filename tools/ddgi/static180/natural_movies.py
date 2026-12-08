"""Continuous, blind paired response movies with no forced atlas freeze."""

import argparse
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from boundary import read_hdr
from curve_movies import checked_inputs
from decay_screen import blind_order, encode
from initial_alpha import EVENT, FPS, PRE, SEED
from run import DEFAULT_FIXTURE, OUT, ROOT, SHAPE, VIEWS, Y, digest, display, write_json

BASE = OUT.parent / "natural-curves"
HISTORIES = OUT.parent / "initial-alpha/screen-875fc4f247af"
STEPS = {"off": ("lit", "dark"), "on": ("dark", "lit")}


def capture(exe, dest, view, op, history, denom, **variables):
    dest.mkdir(parents=True, exist_ok=True)
    signature = dict(
        exe=digest(exe),
        history=(
            digest(history / "state-5") if op in ("alpha-off", "alpha-on") else None
        ),
        view=view,
        op=op,
        denominator=denom,
        variables=variables,
    )
    stamp = dest / "record.json"
    if stamp.exists() and json.loads(stamp.read_bytes()) == signature:
        return
    print(f"Capturing {dest}", flush=True)
    env = {
        **os.environ,
        "STATIC180_VALIDATE": "1",
        "STATIC180_CURVE": "3",
        "STATIC180_HISTORY_DENOM": str(denom),
        **variables,
    }
    env.pop("STATIC180_INDIRECT", None)
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [
                exe,
                DEFAULT_FIXTURE,
                view,
                str(SEED),
                "16",
                op,
                dest,
                history,
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            env=env,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-3000:])
    write_json(stamp, signature)


def mean_reference(folder):
    return np.mean([read_hdr(folder, i) for i in PRE], axis=0, dtype=np.float32)


def compose(root, view, step, before, after, pair, count, regions=None):
    h, w = SHAPE
    font = ImageFont.load_default(size=18)
    start, goal = mean_reference(before), mean_reference(after)
    if regions is None:
        mask = np.fromfile(OUT / f"masks-{view}.bin", "<u4").reshape(SHAPE)
        regions = {"ceiling": ((mask & 1) != 0, Y), "pillar": ((mask & 4) != 0, Y)}
    measurements = [[], []]
    bounds = {
        name: [float((img[mask] @ axis).mean()) for img in (start, goal)]
        for name, (mask, axis) in regions.items()
    }
    if any(not np.isfinite(b).all() for b in bounds.values()):
        raise ValueError("empty measurement region")
    previous = [None, None]
    last_change = [0, 0]

    def frames():
        for i in range(PRE.start, EVENT + count):
            image = Image.new("RGB", (2 * w, h + 32))
            draw = ImageDraw.Draw(image)
            common = read_hdr(before, i) if i < EVENT else None
            for n, folder in enumerate(pair):
                rgb = common if common is not None else read_hdr(folder, i)
                tile = display(rgb)
                if i >= EVENT:
                    if previous[n] is None or not np.array_equal(tile, previous[n]):
                        last_change[n] = i - EVENT
                    previous[n] = tile
                    row = {
                        name: float((rgb[mask] @ axis).mean())
                        for name, (mask, axis) in regions.items()
                    }
                    # Spatial variation in residual light after averaging 12x12 blocks.
                    error = (
                        ((rgb - goal) @ Y)
                        .reshape(h // 12, 12, w // 12, 12)
                        .mean(axis=(1, 3))
                    )
                    row["block_error_std"] = float(error.std())
                    measurements[n].append(row)
                image.paste(Image.fromarray(tile), (n * w, 32))
                draw.text(
                    (n * w + 8, 4),
                    f"{n+1}     {step}     {(i-EVENT)/FPS:+.2f} s",
                    font=font,
                )
            yield image

    clips = root / "clips"
    clips.mkdir(exist_ok=True)
    path = clips / f"{view}-{step}.mp4"
    with TemporaryDirectory(dir=clips) as temp:
        draft = Path(temp) / path.name
        encode(draft, frames(), len(PRE) + count)
        draft.replace(path)
    records = []
    for n, rows in enumerate(measurements):
        t90 = {}
        for name, (a, b) in bounds.items():
            progress = (
                [(row[name] - a) / (b - a) for row in rows] if abs(b - a) > 1e-8 else []
            )
            t90[name] = next(
                (i / FPS for i, v in enumerate(progress) if v >= 0.9), None
            )
        records.append(
            dict(
                first_90_seconds=t90,
                measurements=rows,
                final_identical_display_frames=count - 1 - last_change[n],
            )
        )
    write_json(
        root / f"{view}-{step}.json",
        dict(mp4=digest(path), endpoints=bounds, candidates=records),
    )


def sun():
    inputs = checked_inputs(HISTORIES, BASE / "capture.exe")
    root = BASE / "sun-73"
    root.mkdir(exist_ok=True)
    write_json(
        root / "inputs.json",
        dict(
            binary=inputs["binary"],
            fixture=inputs["fixture"],
            checkpoints=inputs["checkpoints"],
            masks=inputs["masks"],
            seed=SEED,
            curve=3,
            updates=96,
            frames=3600,
        ),
    )
    order = blind_order(root, {v: [1, 4] for v in VIEWS})
    for view in VIEWS:
        for step, (initial, final) in STEPS.items():
            before = HISTORIES / f"{view}-{initial}"
            pair = []
            for n, denom in enumerate(order[view], 1):
                dest = root / f"{view}-{step}-{n}"
                capture(
                    BASE / "capture.exe", dest, view, f"alpha-{step}", before, denom
                )
                pair.append(dest)
            compose(root, view, step, before, HISTORIES / f"{view}-{final}", pair, 3600)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    sun()
