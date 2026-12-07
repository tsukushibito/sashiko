"""Blind screen of six decay curves and the native and fixed-1/192 controls."""

import argparse
import json
import secrets
from pathlib import Path

import av
import numpy as np
from PIL import Image, ImageDraw

from boundary import checkpoints, read_hdr
from decay_capture import BASE, capture, replay, run_root
from flicker_study import VIEWS, masks
from run import (
    DEFAULT_FIXTURE,
    SHAPE,
    Y,
    digest,
    display,
    fixture_digest,
    inputs,
    write_json,
)

SECONDS = (2, 4, 8, 16, 32)
REFERENCE = BASE.parent / "frame-history/boundary-703d64566fcc"


def verified_root(root):
    root = root.resolve()
    saved = json.loads((root / "inputs.json").read_bytes())
    if (
        saved["binary"] != digest(BASE / "capture.exe")
        or saved["checkpoints"] != checkpoints()
        or saved["fixture"] != fixture_digest(DEFAULT_FIXTURE)
    ):
        raise ValueError("renderer, fixture or common histories differ from this study")
    return root


def pixels(dest, i):
    return display(read_hdr(dest, i))


def reference(view, seed):
    dest = REFERENCE / f"response-{view}-{seed}-192"
    return pixels(dest, 4035), digest(dest / "frame-4035.hdr")


def paired(left, right, label):
    h, w = SHAPE
    pair = Image.new("RGB", (2 * w, h + 24))
    pair.paste(Image.fromarray(left), (0, 24))
    pair.paste(Image.fromarray(right), (w, 24))
    draw = ImageDraw.Draw(pair)
    draw.text((4, 4), "1/192 settled reference", fill="white")
    draw.text((w + 4, 4), label, fill="white")
    return pair


def encode(path, sequence, count):
    with av.open(str(path), "w", options={"movflags": "+faststart"}) as video:
        stream = video.add_stream("libx264", rate=60)
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "10", "preset": "fast"}
        for i, image in enumerate(sequence):
            if i == 0:
                stream.width, stream.height = image.size
            for packet in stream.encode(av.VideoFrame.from_image(image)):
                video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    with av.open(str(path)) as video:
        pts = [f.pts * f.time_base * 60 for f in video.decode(video=0)]
    if pts != list(range(count)):
        raise ValueError("unexpected encoded timestamps")


def present(dest, clips, label, ref, seconds, start=180, moving=True):
    # The held still is a quality preview; actual freeze is tested by rendering
    # all 600 frames again in the confirmation run.
    def frames():
        for s in seconds:
            index = start + 60 * s - 1
            if moving:
                for i in range(index - 29, index + 1):
                    yield paired(ref, pixels(dest, i), f"{s}s   approaching snapshot")
            still = paired(ref, pixels(dest, index), f"{s}s   held snapshot")
            still.save(clips / f"{label}-{s:02d}s.png")
            for _ in range(90):
                yield still

    encode(clips / f"{label}.mp4", frames(), len(seconds) * (120 if moving else 90))


def blind_order(folder, cases):
    path = folder / "private-key.json"
    if not path.exists():
        rng = secrets.SystemRandom()
        write_json(path, {v: rng.sample(cases[v], len(cases[v])) for v in VIEWS})
    order = json.loads(path.read_bytes())
    if any(sorted(order[v]) != sorted(cases[v]) for v in VIEWS):
        raise ValueError("blind key belongs to a different round")
    return order


def screen(root):
    base = root / "screen"
    clips = base / "clips"
    clips.mkdir(parents=True, exist_ok=True)
    order = blind_order(base, {v: list(range(8)) for v in VIEWS})
    snapshots = [179 + 60 * s for s in range(1, 33)]
    frames = set(snapshots)
    for s in SECONDS:
        index = 179 + 60 * s
        frames.update(range(index - 29, index + 1))
    report = {}
    for view in VIEWS:
        replay(root / f"replay-{view}", view)
        ref, sha = reference(view, 73)
        cycles, _ = inputs(view)
        regions = masks(view)
        for n, mode in enumerate(order[view], 1):
            label = f"{view}-{n}"
            dest = base / label
            record = capture(dest, view, 73, mode, 180, 2100, frames)
            present(dest, clips, label, ref, SECONDS)
            measurements = {}
            for s in SECONDS:
                image = read_hdr(dest, 179 + 60 * s)
                measurements[s] = dict(
                    normalized_rgb_error=float(
                        abs(image - cycles).sum() / abs(cycles).sum()
                    ),
                    roi={k: float((image[m] @ Y).mean()) for k, m in regions.items()},
                )
            report[label] = dict(
                mode=mode,
                reference=sha,
                mp4=digest(clips / f"{label}.mp4"),
                samples=measurements,
                rays=record["rays"],
                instrumented_gpu_ms_median=record["instrumented_gpu_ms_median"],
            )
    write_json(base / "results.json", report)
    print(clips, flush=True)


def refine(root, ratings):
    # Ratings are accepted before consulting the anonymous key.
    base = root / "screen"
    expected = {f"{view}-{n}" for view in VIEWS for n in range(1, 9)}
    if set(ratings) != expected or any(
        s not in (*SECONDS, None) for s in ratings.values()
    ):
        raise ValueError("expected the first acceptable time (or null) for every clip")
    saved = base / "ratings.json"
    if saved.exists() and json.loads(saved.read_bytes()) != ratings:
        raise ValueError("preserve the original screening ratings")
    write_json(saved, ratings)
    orders = json.loads((base / "private-key.json").read_bytes())
    fine = root / "refine"
    clips = fine / "clips"
    clips.mkdir(parents=True, exist_ok=True)
    cases = {
        v: [
            i
            for i, m in enumerate(orders[v], 1)
            if 1 <= m <= 6 and ratings[f"{v}-{i}"] is not None
        ]
        for v in VIEWS
    }
    order = blind_order(fine, cases)
    for v in VIEWS:
        ref, _ = reference(v, 73)
        for n, i in enumerate(order[v], 1):
            label = f"{v}-{i}"
            high = ratings[label]
            low = max((x for x in SECONDS if x < high), default=0)
            present(
                base / label,
                clips,
                f"{v}-{n}",
                ref,
                range(low + 1, high + 1),
                moving=False,
            )
    print(clips, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refine", type=Path, metavar="RATINGS_JSON")
    parser.add_argument(
        "--root",
        type=Path,
        help="Existing study with the same executable and checkpoint hashes",
    )
    args = parser.parse_args()
    root = verified_root(args.root) if args.root else run_root()
    if args.refine:
        refine(root, json.loads(args.refine.read_bytes()))
    else:
        screen(root)
