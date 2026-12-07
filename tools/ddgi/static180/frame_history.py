"""Capture a blinded, paired first round of the frame-history study."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess

import av
import numpy as np

from build import HERE
from flicker_study import ORIGINAL, VIEWS, hdr, masks, verify_inputs
from history import summarize
from run import DEFAULT_FIXTURE, OUT, ROOT, SHAPE, Y, digest, display, write_json
from study import encode

BASE = OUT.parent / "frame-history"
PROBES = 11968


def check_first_frame(dest, checkpoint, denominator, static_rays):
    # Frame 180 is even. The pilot contributes no lighting observations and
    # the static Sponza fixture has no dynamic rays at this boundary.
    old = np.fromfile(checkpoint / "state-5", "<u4")
    new = np.fromfile(dest / "first-state.bin", "<u4")
    bins = new[old.size:].reshape(PROBES, 64, 4)
    hits = bins[:, :, 0]
    if hits.sum(dtype=np.uint64) != static_rays or hits.max() < 2:
        raise ValueError("frame scratch does not account for the static observations")
    start = 384 + 3 * PROBES
    stop = start + 1106 * PROBES
    def lights(state):
        records = state[start:stop].reshape(PROBES, 1106)
        return records[:, 74:330].reshape(PROBES, 64, 4)

    before, after = lights(old), lights(new)
    rgb = before[:, :, 1:].view("<f4")
    mean = bins[:, :, 1:].view("<f4")
    actual = after[:, :, 1:].view("<f4")
    observed = hits != 0
    alpha = np.where(before[:, :, 0] == 0, 1., 1. / denominator)[observed, None]
    expected = rgb[observed] * (1. - alpha) + mean[observed] * alpha
    np.testing.assert_allclose(actual[observed], expected, rtol=2e-6, atol=1e-7)
    np.testing.assert_array_equal(actual[~observed], rgb[~observed])
    return dict(total=int(hits.sum()), bins=int(observed.sum()), peak=int(hits.max()))


def capture(exe, view, denominator, dest, checkpoint):
    dest.mkdir(exist_ok=True)
    audit = denominator != 0
    env = {**os.environ, "STATIC180_VALIDATE": "1", "STATIC180_HISTORY_DENOM": str(denominator)}
    if audit:
        env["STATIC180_AUDIT_FRAME_BINS"] = "1"
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [exe, DEFAULT_FIXTURE, view, "73", "16", "movie", dest, checkpoint,
             OUT / f"masks-{view}.bin"],
            cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, env=env,
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-3000:])
    rows = np.fromfile(dest / "rows.bin", "<u4").reshape(180, 16)
    if not (rows[:, 11] == PROBES * 16).all() or rows[:, 12].any():
        raise ValueError("static or dynamic ray budget changed")
    return check_first_frame(dest, checkpoint, denominator, int(rows[0, 11])) if audit else None


def mp4_and_metrics(dest, view):
    regions = masks(view)
    series = {name: [] for name in regions}
    path = dest / "movie.mp4"
    with av.open(str(path), "w", options={"movflags": "+faststart"}) as video:
        stream = video.add_stream("libx264", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "10", "preset": "fast"}
        for i in range(180, 360):
            pixels = display(hdr(dest, i).astype("f4"))
            for name, mask in regions.items():
                series[name].append(float((pixels[mask] @ Y).mean()))
            for packet in stream.encode(av.VideoFrame.from_ndarray(pixels, format="rgb24")):
                video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    with av.open(str(path)) as video:
        times = [frame.pts * frame.time_base * 60 for frame in video.decode(video=0)]
        if times != list(range(180)):
            raise ValueError("MP4 frame count or presentation times changed")
    return {name: summarize(values) for name, values in series.items()}


def screen(denominators):
    exe = BASE / "capture.exe"
    original = json.loads((ORIGINAL / "inputs.json").read_bytes())
    checkpoints = {view: verify_inputs(view, ORIGINAL) for view in VIEWS}
    signature = dict(binary=digest(exe), source=digest(Path(__file__)),
                     fixture=original["fixture"], denominators=denominators, seed=73,
                     checkpoints={v: original[v] for v in VIEWS},
                     masks={v: digest(OUT / f"masks-{v}.bin") for v in VIEWS})
    run_id = hashlib.sha256(json.dumps(signature, sort_keys=True).encode()).hexdigest()[:12]
    base = BASE / f"screen-73-{run_id}"
    clips = base / "clips"
    clips.mkdir(exist_ok=True, parents=True)
    write_json(base / "inputs.json", signature)
    key = base / "private-key.json"
    if not key.exists():
        rng = secrets.SystemRandom()
        write_json(key, {v: rng.sample(denominators, len(denominators)) for v in VIEWS})
    order = json.loads(key.read_bytes())
    for view in VIEWS:
        for number, denominator in enumerate(order[view], 1):
            label = f"{view}-{number}"
            dest = base / label
            stamp = dest / "verified.json"
            if not stamp.exists():
                print(f"Capturing {label}", flush=True)
                audit = capture(exe, view, denominator, dest, checkpoints[view])
                encode(dest)
                metrics = mp4_and_metrics(dest, view)
                write_json(stamp, dict(audit=audit, regions=metrics,
                           media={ext: digest(dest / f"movie.{ext}") for ext in ("webm", "mp4")}))
            for ext, expected in json.loads(stamp.read_bytes())["media"].items():
                src = dest / f"movie.{ext}"
                if digest(src) != expected:
                    raise ValueError(f"movie checksum changed for {label}")
                shutil.copyfile(src, clips / f"{label}.{ext}")
    template = (HERE / "review.html").read_text(encoding="utf-8")
    options = "".join(f"<option>{i}</option>" for i in range(1, len(denominators) + 1))
    template = template.replace("<option>1</option><option>2</option><option>3</option>", options)
    (clips / "index.html").write_text(template, encoding="utf-8")
    print(clips / "index.html", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--denominators", type=int, nargs="+", default=[0, 1, 4, 16, 64, 256],
                        help="0 for native, otherwise the reciprocal frame weight")
    args = parser.parse_args()
    if len(set(args.denominators)) != len(args.denominators) or any(
        not 0 <= n <= 65536 for n in args.denominators
    ):
        parser.error("expected distinct denominators in 0..65536")
    screen(args.denominators)
