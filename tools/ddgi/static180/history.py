"""Compare per-observation lighting history weights from the same warm checkpoint."""

import argparse
import json
import os
import subprocess

import av
import cv2
import numpy as np

from flicker_study import ORIGINAL, VIEWS, hdr, masks, verify_inputs
from run import DEFAULT_FIXTURE, OUT, ROOT, SHAPE, Y, digest, display, write_json

BASE = OUT.parent / "history180"
# Reciprocal new-sample weights. Distinguish constant 63/64 from native confidence.
CASES = {
    "0%": 1,
    "50%": 2,
    "90%": 10,
    "native": 0,
    "98.4375%": 64,
    "99.6094%": 256,
    "99.9023%": 1024,
    "99.9756%": 4096,
    "100%": 0xFFFFFFFF,
}


def folder(view, denominator):
    return BASE / f"{view}-{denominator}"


def capture():
    exe = BASE / "capture.exe"
    binary = digest(exe)
    manifest = json.loads((ORIGINAL / "inputs.json").read_bytes())
    for view in VIEWS:
        checkpoint = verify_inputs(view, ORIGINAL)
        mask = OUT / f"masks-{view}.bin"
        for label, denominator in CASES.items():
            dest = folder(view, denominator)
            dest.mkdir(parents=True, exist_ok=True)
            stamp = dest / "complete.json"
            signature = dict(
                binary=binary,
                checkpoint=manifest[view],
                fixture=manifest["fixture"],
                seed=73,
                denominator=denominator,
                mask=digest(mask),
            )
            if stamp.exists() and json.loads(stamp.read_bytes()) == signature:
                continue
            stamp.unlink(missing_ok=True)
            print(view, label, flush=True)
            with (dest / "run.log").open("w") as log:
                rc = subprocess.run(
                    [
                        exe,
                        DEFAULT_FIXTURE,
                        view,
                        "73",
                        "16",
                        "movie",
                        dest,
                        checkpoint,
                        mask,
                    ],
                    cwd=ROOT,
                    stdout=log,
                    stderr=subprocess.STDOUT,
                    env={
                        **os.environ,
                        "STATIC180_HISTORY_DENOM": str(denominator),
                        "STATIC180_VALIDATE": "1",
                    },
                ).returncode
            if rc:
                raise RuntimeError(
                    (dest / "run.log").read_text(errors="replace")[-3000:]
                )
            counters = np.fromfile(dest / "rows.bin", "<u4").reshape(180, 16)
            if not (counters[:, 11] == 11968 * 16).all():
                raise ValueError("static ray budget changed")
            write_json(stamp, signature)


def summarize(series):
    a = np.array(series)
    return dict(
        mean=float(a.mean()),
        max_step=float(np.abs(np.diff(a)).max()),
        max_swing=float(max(np.ptp(a[i : i + 31]) for i in range(len(a) - 30))),
        frames=series,
    )


def report(view):
    regions = masks(view)
    series = {label: {name: [] for name in regions} for label in CASES}
    previous = {}
    worst_pixel_mad = {label: 0.0 for label in CASES}
    h, w = SHAPE
    path = BASE / f"{view}-history.mp4"
    with av.open(str(path), "w", options={"movflags": "+faststart"}) as video:
        stream = video.add_stream("libx264", rate=60)
        stream.width, stream.height = 3 * w, 3 * (h + 28)
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "10", "preset": "fast"}
        canvas = np.zeros((stream.height, stream.width, 3), "u1")
        for i in range(180, 360):
            for k, (label, denominator) in enumerate(CASES.items()):
                raw = hdr(folder(view, denominator), i).astype("f4")
                if not np.isfinite(raw).all():
                    raise ValueError(f"nonfinite HDR: {view} {label} {i}")
                pixels = display(raw)
                lum = pixels @ Y
                for name, mask in regions.items():
                    series[label][name].append(float(lum[mask].mean()))
                if i > 180:
                    mad = np.abs(lum - previous[label]).mean()
                    worst_pixel_mad[label] = max(worst_pixel_mad[label], float(mad))
                previous[label] = lum
                x, y = (k % 3) * w, (k // 3) * (h + 28)
                canvas[y + 28 : y + 28 + h, x : x + w] = pixels
                if i == 180:
                    text = "Current ADGI" if label == "native" else "History " + label
                    cv2.putText(
                        canvas,
                        text,
                        (x + 10, y + 20),
                        cv2.FONT_HERSHEY_SIMPLEX,
                        0.58,
                        (255, 255, 255),
                        1,
                        cv2.LINE_AA,
                    )
            frame = av.VideoFrame.from_ndarray(canvas, format="rgb24")
            for packet in stream.encode(frame):
                video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    with av.open(str(path)) as video:
        pts = [f.pts * f.time_base for f in video.decode(video=0)]
        assert len(pts) == 180 and all(t * 60 == i for i, t in enumerate(pts))
    write_json(
        BASE / f"{view}.json",
        {
            label: dict(
                denominator=d,
                regions={k: summarize(a) for k, a in series[label].items()},
                worst_fullscreen_pixel_mad=worst_pixel_mad[label],
            )
            for label, d in CASES.items()
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("capture", "report", "all"))
    args = parser.parse_args()
    if args.stage in ("capture", "all"):
        capture()
    if args.stage in ("report", "all"):
        for view in VIEWS:
            report(view)
