"""Verify paired frame-history weights in Sponza, then measure a lighting step."""

import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess

from run import (
    DEFAULT_FIXTURE,
    OUT,
    ROOT,
    SHAPE,
    Y,
    digest,
    display,
    fixture_digest,
    inputs,
    write_json,
)
from flicker_study import ORIGINAL, VIEWS, hdr, masks, verify_inputs
from frame_history import BASE, PROBES
from history import summarize
from study import SAVED

import av
import numpy as np

SEEDS = (73, 91, 113)
WEIGHTS = (128, 192)
OFF = 4096
RANGES = {
    "boundary": (180, 780),
    "startup": (0, 1800),
    "dark-reference": (0, 60),
    "response": (180, OFF + 1800),
}


def checkpoints():
    fixture = fixture_digest(DEFAULT_FIXTURE)
    records = {}
    for view in VIEWS:
        verify_inputs(view, ORIGINAL)
        for seed in SEEDS:
            parent = OUT / f"{view}-{seed}-continuous/complete.json"
            sign = json.loads(parent.read_bytes())["signature"]
            mask_hash = digest(OUT / f"masks-{view}.bin")
            if (
                sign["view"],
                sign["seed"],
                sign["samples"],
                sign["mode"],
                sign["fixture"],
                sign["mask"],
            ) != (view, seed, 16, "continuous", fixture, mask_hash) or sign[
                "binary"
            ] != digest(
                OUT / "capture.exe"
            ):
                raise ValueError(
                    "common warm history does not match the fixed-16 fixture"
                )
            folder = OUT / f"{view}-{seed}-checkpoint"
            records[f"{view}-{seed}"] = dict(
                files={f: digest(folder / f) for f in SAVED},
                parent=digest(parent),
                mask=mask_hash,
            )
    return records


def execute(dest, mode, view, seed, denom):
    dest.mkdir(parents=True, exist_ok=True)
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [
                BASE / "capture.exe",
                DEFAULT_FIXTURE,
                view,
                str(seed),
                "16",
                mode,
                dest,
                OUT / f"{view}-{seed}-checkpoint",
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            stdout=log,
            stderr=subprocess.STDOUT,
            env={
                **os.environ,
                "STATIC180_VALIDATE": "1",
                "STATIC180_HISTORY_DENOM": str(denom),
            },
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-3000:])
    start, end = RANGES[mode]
    blocks = []
    for first in range(start, end, 180):
        last = min(end, first + 180)
        block = np.fromfile(dest / f"counts-{last-1}.bin", "<u4").reshape(180, 16)
        blocks.append(block[: last - first, 9:])
    rays = np.concatenate(blocks)
    if (
        len(rays) != end - start
        or (rays[:, 2] > PROBES * 16).any()
        or (mode != "dark-reference" and not rays[:, 2].any())
    ):
        raise ValueError("invalid static ray counts or duration")
    return {
        "frames": len(rays),
        "static_range": [int(rays[:, 2].min()), int(rays[:, 2].max())],
        "dynamic_max": int(rays[:, 3].max()),
    }


def read_hdr(dest, index):
    image = hdr(dest, index).astype("f4")
    if not np.isfinite(image).all():
        raise ValueError(f"invalid HDR in {dest.name} at frame {index}")
    return image


def movie(dest, mode, view):
    start, end = RANGES[mode]
    regions = masks(view)
    series = {name: [] for name in regions}
    with av.open(
        str(dest / "movie.mp4"), "w", options={"movflags": "+faststart"}
    ) as video:
        stream = video.add_stream("libx264", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "10", "preset": "fast"}
        for index in range(start, end):
            pixels = display(read_hdr(dest, index))
            for name, mask in regions.items():
                series[name].append(float((pixels[mask] @ Y).mean()))
            frame = av.VideoFrame.from_ndarray(pixels, format="rgb24")
            for packet in stream.encode(frame):
                video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    with av.open(str(dest / "movie.mp4")) as video:
        times = [frame.pts * frame.time_base * 60 for frame in video.decode(video=0)]
        if times != list(range(end - start)):
            raise ValueError("incorrect movie duration or presentation timestamps")
    return {name: summarize(values) for name, values in series.items()}


def region_series(dest, indices, regions):
    values = {name: [] for name in regions}
    for i in indices:
        image = read_hdr(dest, i)
        for name, mask in regions.items():
            values[name].append(float((image[mask] @ Y).mean()))
    return values


def response(dest, view, reference, unlit):
    regions = masks(view)
    windows = []
    for start in (OFF - 300, OFF - 180):
        # Both windows use the normal Shaded view, matching the Cycles reference.
        total = np.zeros((*SHAPE, 3), "f8")
        for i in range(start, start + 120):
            total += read_hdr(dest, i)
        image = total / 120
        windows.append(
            {
                "start": start,
                "frames": 120,
                "normalized_rgb_error": float(
                    np.abs(image - reference).sum() / np.abs(reference).sum()
                ),
                "luminance": {
                    name: float((image[mask] @ Y).mean())
                    for name, mask in regions.items()
                },
            }
        )
    pre = region_series(dest, range(OFF - 60, OFF), regions)
    indices = range(OFF, RANGES["response"][1], 6)
    post = region_series(dest, indices, regions)
    steps = {}
    for name, samples in post.items():
        lit = float(np.mean(pre[name]))
        dark = float(np.mean(unlit[name]))
        if lit <= dark:
            raise ValueError(f"no measurable light-off step for {name}")
        target = dark + 0.1 * (lit - dark)
        crossings = np.flatnonzero(np.asarray(samples) <= target)
        # Count the first completed post-switch frame as frame 1.
        t90 = None if not len(crossings) else 1 + 6 * int(crossings[0])
        steps[name] = dict(
            lit=lit,
            dark=dark,
            threshold=target,
            first_sampled_t90_frame=t90,
            sample_stride=6,
            post=samples,
            pre=pre[name],
        )
    return dict(
        lit_windows=windows,
        cycles_luminance={
            name: float((reference[mask] @ Y).mean()) for name, mask in regions.items()
        },
        step=steps,
    )


def main():
    signature = dict(
        checkpoints=checkpoints(),
        fixture=fixture_digest(DEFAULT_FIXTURE),
        binary=digest(BASE / "capture.exe"),
        script=digest(Path(__file__)),
        weights=WEIGHTS,
        seeds=SEEDS,
        ranges=RANGES,
    )
    series_id = hashlib.sha256(
        json.dumps(signature, sort_keys=True).encode()
    ).hexdigest()[:12]
    root = BASE / f"boundary-{series_id}"
    root.mkdir(exist_ok=True)
    write_json(root / "inputs.json", signature)
    print(root, flush=True)
    key = root / "private-key.json"
    modes = ("boundary", "startup")
    if not key.exists():
        cases = [(seed, d) for seed in SEEDS for d in WEIGHTS]
        rng = secrets.SystemRandom()
        write_json(
            key,
            {mode: {v: rng.sample(cases, len(cases)) for v in VIEWS} for mode in modes},
        )
    orders = json.loads(key.read_bytes())
    for mode in modes:
        clips = root / mode / "clips"
        clips.mkdir(parents=True, exist_ok=True)
        for view in VIEWS:
            for number, (seed, denom) in enumerate(orders[mode][view], 1):
                label = f"{view}-{number}"
                dest = clips.parent / label
                print(mode, label, flush=True)
                stamp = dest / "verified.json"
                if not stamp.exists():
                    counters = execute(dest, mode, view, seed, denom)
                    regions = movie(dest, mode, view)
                    write_json(
                        stamp,
                        dict(
                            counters=counters,
                            regions=regions,
                            mp4=digest(dest / "movie.mp4"),
                        ),
                    )
                if digest(dest / "movie.mp4") != json.loads(stamp.read_bytes())["mp4"]:
                    raise ValueError("verified movie changed")
                shutil.copyfile(dest / "movie.mp4", clips / f"{label}.mp4")
        print("Review ready:", clips, flush=True)
    for view in VIEWS:
        reference, _ = inputs(view)
        dest = root / f"dark-{view}"
        if not (dest / "verified.json").exists():
            counters = execute(dest, "dark-reference", view, 73, 0)
            values = region_series(dest, range(60), masks(view))
            write_json(dest / "verified.json", dict(counters=counters, regions=values))
        dark = json.loads((dest / "verified.json").read_bytes())["regions"]
        for seed in SEEDS:
            for denom in (0, *WEIGHTS):
                dest = root / f"response-{view}-{seed}-{denom}"
                print(dest.name, flush=True)
                if not (dest / "verified.json").exists():
                    counters = execute(dest, "response", view, seed, denom)
                    metrics = response(dest, view, reference, dark)
                    write_json(
                        dest / "verified.json", dict(counters=counters, **metrics)
                    )


if __name__ == "__main__":
    main()
