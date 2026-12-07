"""Blind Sponza sleep study. Build with build.py --sleep first."""

import argparse
import hashlib
import json
from pathlib import Path
import secrets
import shutil
import subprocess

import av
import numpy as np

from build import HERE, OUT, ROOT
from run import (
    DEFAULT_FIXTURE,
    SHAPE,
    VIEWS,
    digest,
    display,
    fixture_digest,
    inputs,
    write_json,
)

STUDY = OUT.parent / "sleep180"
POLICIES = ("constant", "direct", "staged")
STATES = ("full", "low", "confirm", "asleep")
SAVED = ("previous.hdr", "state-3", "state-4", "state-5", "state-7")


def invoke(exe, fixture, view, seed, mode, dest, checkpoint, policy):
    dest.mkdir(exist_ok=True, parents=True)
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [
                exe,
                fixture,
                view,
                str(seed),
                "16",
                mode,
                dest,
                checkpoint,
                OUT / f"masks-{view}.bin",
                policy,
            ],
            cwd=ROOT,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-2000:])


def history(fixture, view, seed):
    # Reuse the completed static180 controls only for the same cooked fixture.
    old = OUT / f"{view}-{seed}-checkpoint"
    record = OUT / f"{view}-{seed}-continuous/complete.json"
    if record.exists():
        sign = json.loads(record.read_bytes())["signature"]
        if sign["fixture"] == fixture_digest(fixture) and all(
            (old / f).is_file() for f in (*SAVED, "lighting-model")
        ):
            return old
    exe = STUDY / "capture.exe"
    dest = (
        STUDY
        / f"history-{view}-{seed}-{fixture_digest(fixture)[:12]}-{digest(exe)[:12]}"
    )
    if not (dest / "complete.json").exists():
        invoke(exe, fixture, view, seed, "continuous", dest, dest, "constant")
        write_json(
            dest / "complete.json", {name: digest(dest / name) for name in SAVED}
        )
    return dest


def encode(folder):
    target = folder / "movie.webm"
    decoded_hashes = []
    with av.open(str(target), "w") as out:
        stream = out.add_stream("libvpx-vp9", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "gbrp"
        stream.codec_context.colorspace = 0
        stream.options = {"lossless": "1", "cpu-used": "5", "row-mt": "1"}
        for i in range(180, 360):
            rgb = np.fromfile(folder / f"frame-{i}.hdr", "<f2").reshape(*SHAPE, 4)[
                :, :, :3
            ]
            if not np.isfinite(rgb).all():
                raise ValueError(f"nonfinite image at {i}")
            pixels = display(rgb.astype("float32"))
            decoded_hashes.append(hashlib.sha256(pixels).digest())
            frame = av.VideoFrame.from_ndarray(pixels, format="rgb24")
            for packet in stream.encode(frame):
                out.mux(packet)
        for packet in stream.encode():
            out.mux(packet)
    with av.open(str(target)) as video:
        track = video.streams.video[0]
        if (track.width, track.height, track.average_rate) != (576, 444, 60):
            raise ValueError("review video format mismatch")
        count = 0
        for count, frame in enumerate(video.decode(track), 1):
            if abs(float(frame.pts * frame.time_base) - (count - 1) / 60) > 0.000501:
                raise ValueError("missing or repeated presentation timestamp")
            if (
                hashlib.sha256(frame.to_ndarray(format="rgb24")).digest()
                != decoded_hashes[count - 1]
            ):
                raise ValueError("lossless RGB verification failed")
        if count != 180:
            raise ValueError("incomplete review video")


def windows(folder, policy):
    result = []
    if policy != "constant":
        for index in range(195, 360, 16):
            raw = np.fromfile(folder / f"policy-{index}.bin", "<u4")
            mode, _, _, _, total, reached, changed, delta, valid, frame, previous, _ = (
                raw
            )
            if int(frame) != index + 1:
                if result and result[-1]["next"] == "asleep":
                    continue
                raise ValueError("missing GPU decision")
            result.append(
                dict(
                    end=int(frame) - 180,
                    previous=STATES[previous],
                    next=STATES[mode],
                    eligible=int(total),
                    reached=int(reached),
                    changed=int(changed),
                    p95=float(delta.view("<f4")),
                    valid=bool(valid),
                )
            )
    return result


def validate_budget(folder, decisions):
    """Check the actual static-ray series against the GPU's selected budget."""
    raw = np.fromfile(folder / "rows.bin", "<u4").reshape(180, 16)
    if not np.isfinite(raw[:, :9].view("<f4")).all():
        raise ValueError("invalid GPU image series")
    next_mode = {row["end"]: row["next"] for row in decisions}
    mode = "full"
    for i, row in enumerate(raw):
        mode = next_mode.get(i, mode)
        budget = {"full": 16, "confirm": 16, "low": 8, "asleep": 0}[mode]
        # A chain can miss a valid proposal. A skipped update can retain its
        # previous counters, so compare the shaded HDR frames during sleep.
        if budget and not 0 < row[11] <= 11968 * budget:
            raise ValueError(f"invalid static rays in event frame {i+1}")
        if mode == "asleep" and digest(folder / f"frame-{180+i}.hdr") != digest(
            folder / f"frame-{179+i}.hdr"
        ):
            raise ValueError(f"frozen image changed in event frame {i+1}")


def prepare_review(fixture, seed):
    exe = STUDY / "capture.exe"
    checkpoints = {}
    signature = {
        "capture": digest(exe),
        "fixture": fixture_digest(fixture),
        "seed": seed,
    }
    OUT.mkdir(exist_ok=True, parents=True)
    for view in VIEWS:
        inputs(view)
        checkpoints[view] = history(fixture, view, seed)
        signature[view] = {n: digest(checkpoints[view] / n) for n in SAVED}
    run_id = hashlib.sha256(json.dumps(signature, sort_keys=True).encode()).hexdigest()[
        :12
    ]
    base = STUDY / f"review-{seed}-{run_id}"
    review = base / "clips"
    review.mkdir(exist_ok=True, parents=True)
    mapping = base / "private-key.json"
    if not mapping.exists():
        order = {}
        for view in VIEWS:
            codes = secrets.SystemRandom().sample(POLICIES, len(POLICIES))
            while codes in order.values():
                codes = secrets.SystemRandom().sample(POLICIES, len(POLICIES))
            order[view] = codes
        write_json(mapping, order)
    order = json.loads(mapping.read_bytes())
    write_json(base / "inputs.json", signature)
    for view in VIEWS:
        for number, policy in enumerate(order[view], 1):
            folder = base / f"{view}-{policy}"
            if not (folder / "verified.json").exists():
                invoke(
                    exe, fixture, view, seed, "movie", folder, checkpoints[view], policy
                )
                encode(folder)
                data = windows(folder, policy)
                validate_budget(folder, data)
                sleep = next((r["end"] for r in data if r["next"] == "asleep"), None)
                write_json(
                    folder / "verified.json",
                    dict(
                        windows=data,
                        asleep_frames=180 - sleep if sleep else 0,
                        movie=digest(folder / "movie.webm"),
                    ),
                )
            if (
                digest(folder / "movie.webm")
                != json.loads((folder / "verified.json").read_bytes())["movie"]
            ):
                raise ValueError("recorded clip checksum mismatch")
            shutil.copyfile(folder / "movie.webm", review / f"{view}-{number}.webm")
    shutil.copyfile(HERE / "review.html", review / "index.html")
    return base, checkpoints


def benchmark(base, checkpoints, fixture, seed, votes):
    key = json.loads((base / "private-key.json").read_bytes())
    votes = json.loads(votes.read_bytes())
    if votes["review"] != base.name:
        raise ValueError("ratings must identify the reviewed clips")
    for view in VIEWS:
        for policy in ("direct", "staged"):
            clip = f"{view}-{key[view].index(policy)+1}"
            result = json.loads((base / f"{view}-{policy}/verified.json").read_bytes())
            if votes["clips"].get(clip) != "pass" or result["asleep_frames"] < 32:
                raise ValueError("visual or post-sleep duration criterion not met")
    exe = STUDY / "timing.exe"
    report = {}
    for view in VIEWS:
        rows = []
        for i, policy in enumerate(("direct", "staged", "staged", "direct")):
            dest = base / f"time-{view}-{i}"
            invoke(exe, fixture, view, seed, "timing", dest, checkpoints[view], policy)
            times = np.loadtxt(dest / "gpu-ms.csv", delimiter=",")
            if (
                not np.array_equal(times[:, 0], np.arange(181, 361))
                or not (times[:, 1] > 0).all()
            ):
                raise ValueError("invalid GPU timestamps")
            stop = int.from_bytes((dest / "sleep-frame.bin").read_bytes(), "little")
            rows.append(
                dict(
                    policy=policy,
                    sleep_after=stop - 180 if stop else None,
                    total_ms=float(times[:, 1].sum()),
                    p95_ms=float(np.percentile(times[:, 1], 95)),
                )
            )
        report[view] = dict(
            runs=rows,
            passed=all(
                r["sleep_after"] is not None and 0 < r["sleep_after"] <= 148
                for r in rows
            )
            and rows[1]["total_ms"] < rows[0]["total_ms"]
            and rows[2]["total_ms"] < rows[3]["total_ms"],
        )
    write_json(base / "timing.json", report)
    return all(v["passed"] for v in report.values())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=DEFAULT_FIXTURE)
    parser.add_argument("--seed", type=int, choices=(73, 91), default=73)
    parser.add_argument("--ratings", type=Path)
    args = parser.parse_args()
    fixture = args.fixture.resolve()
    directory, checkpoints = prepare_review(fixture, args.seed)
    print(directory / "clips/index.html", flush=True)
    if (
        args.ratings
        and benchmark(directory, checkpoints, fixture, args.seed, args.ratings)
        and args.seed == 73
    ):
        print(prepare_review(fixture, 91)[0] / "clips/index.html")
