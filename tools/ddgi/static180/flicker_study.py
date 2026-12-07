"""Reproduce fixed-16 flicker and render crossed lighting/visibility states."""

import argparse
import json
from pathlib import Path
import subprocess

import av
import numpy as np

from run import (
    DEFAULT_FIXTURE,
    OUT,
    ROOT,
    SHAPE,
    Y,
    digest,
    display,
    fixture_digest,
    write_json,
)
from study import SAVED

BASE = OUT.parent / "flicker180"
ORIGINAL = OUT.parent / "sleep180/review-73-ec1535515fb5"
VIEWS = ("renderer", "gallery")


def masks(view):
    mask = np.fromfile(OUT / f"masks-{view}.bin", "<u4").reshape(SHAPE)
    if view == "gallery":
        return {"ceiling": (mask & 1) != 0}
    floor = np.zeros(SHAPE, bool)
    floor[320:352, 288:320] = True
    return {"floor": floor, "pillar": (mask & 4) != 0, "blue": (mask & 2) != 0}


def hdr(folder, i):
    return np.fromfile(folder / f"frame-{i}.hdr", "<f2").reshape(*SHAPE, 4)[:, :, :3]


def means(image, regions):
    return {
        name: float((display(image[mask].astype("f4")) @ Y).mean())
        for name, mask in regions.items()
    }


def events(folder, view, original=None):
    regions = masks(view)
    rows = [means(hdr(folder, i), regions) for i in range(180, 360)]
    result = {}
    for name in regions:
        series = [r[name] for r in rows]
        for label, window in (("step", 1), ("swing", 30)):
            key = f"{name}-{label}"
            sign = np.sign(original[key]["delta"]) if original else None
            candidates = [
                (series[b] - series[a], a, b)
                for b in range(1, 180)
                for a in range(max(0, b - window), b)
            ]
            delta, a, b = max(
                candidates, key=lambda x: x[0] * sign if sign else abs(x[0])
            )
            result[key] = dict(first=a + 180, second=b + 180, delta=delta)
            if original:
                result[key]["reproduced"] = bool(
                    delta * sign >= abs(original[key]["delta"]) * 0.5
                )
    return result


def invoke(view, mode, dest, source, cwd=ROOT):
    dest.mkdir(parents=True, exist_ok=True)
    exe = (BASE if cwd == ROOT else cwd) / "capture.exe"
    with (dest / "run.log").open("w") as log:
        status = subprocess.run(
            [
                exe,
                DEFAULT_FIXTURE,
                view,
                "73",
                "16",
                mode,
                dest,
                source,
                OUT / f"masks-{view}.bin",
            ],
            cwd=cwd,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if status.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-3000:])


def verify_inputs(view, original):
    manifest = json.loads((original / "inputs.json").read_bytes())
    checkpoint = OUT / f"{view}-73-checkpoint"
    if (
        manifest["seed"] != 73
        or manifest["fixture"] != fixture_digest(DEFAULT_FIXTURE)
        or manifest[view] != {name: digest(checkpoint / name) for name in SAVED}
    ):
        raise ValueError(
            "fixture, seed or checkpoint differs from the original capture"
        )
    return checkpoint


def capture(view, original_dir):
    checkpoint = verify_inputs(view, original_dir)
    original = events(original_dir / f"{view}-constant", view)
    write_json(BASE / f"{view}-original.json", original)
    dest = BASE / view
    invoke(view, "flicker", dest, checkpoint)
    write_json(dest / "events.json", events(dest, view, original))


def replay(view, dest, jobs, cwd=ROOT):
    dest.mkdir(exist_ok=True, parents=True)
    (dest / "jobs.txt").write_text("".join(" ".join(map(str, j)) + "\n" for j in jobs))
    invoke(view, "replay", dest, BASE / view, cwd)


def movie(view):
    path = BASE / f"{view}-fixed16.mp4"
    with av.open(str(path), "w", options={"movflags": "+faststart"}) as video:
        stream = video.add_stream("libx264", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "8", "preset": "fast"}
        for i in range(180, 360):
            frame = av.VideoFrame.from_ndarray(
                display(hdr(BASE / view, i).astype("f4")), format="rgb24"
            )
            for packet in stream.encode(frame):
                video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    with av.open(str(path)) as video:
        frames = [f.pts * f.time_base for f in video.decode(video=0)]
        assert len(frames) == 180 and all(t * 60 == i for i, t in enumerate(frames))


def cross(view):
    source = BASE / view
    data = json.loads((source / "events.json").read_bytes())
    regions = masks(view)
    dest = BASE / f"{view}-cross"
    jobs = []
    for e in data.values():
        jobs.extend((e["first"], e["second"], field, 0, 11968) for field in range(4))
    replay(view, dest, jobs)
    for k, (name, e) in enumerate(data.items()):
        start = 180 + 4 * k
        for offset, original in [(0, e["first"]), (3, e["second"])]:
            if not np.array_equal(hdr(source, original), hdr(dest, start + offset)):
                raise ValueError(f"{view} {name}: replay RGB differs at {original}")
        region = name.split("-")[0]
        values = [
            means(hdr(dest, start + i), {region: regions[region]})[region]
            for i in range(4)
        ]
        a, l, g, b = values
        e.update(light=l - a, geometry=g - a, interaction=b - l - g + a, levels=values)
    write_json(BASE / f"{view}-cross.json", data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("capture", "cross", "movie"))
    parser.add_argument("view", choices=VIEWS)
    parser.add_argument("--original", type=Path, default=ORIGINAL)
    args = parser.parse_args()
    if args.stage == "capture":
        capture(args.view, args.original)
    else:
        {"cross": cross, "movie": movie}[args.stage](args.view)
