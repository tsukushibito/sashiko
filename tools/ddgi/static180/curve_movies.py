"""Render six synchronized Sponza gain curves per view from settled light states."""

import argparse
import hashlib
import json
import os
import secrets
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from curve_build import EVENT, HOLD, TRACK, UPDATES
from decay_screen import encode, pixels
from frame_history import PROBES
from initial_alpha import FPS, PRE, SEED, screen_inputs, screen_root
from run import (
    DEFAULT_FIXTURE,
    OUT,
    ROOT,
    SHAPE,
    VIEWS,
    digest,
    fixture_digest,
    write_json,
)
from study import SAVED

BASE = OUT.parent / "curves"
CASES = [(denom, curve) for denom in (8, 16) for curve in (1, 2, 3)]
STEPS = (("off", "lit"), ("on", "dark"))
END = EVENT + TRACK + HOLD


def checked_inputs(histories, binary=BASE / "capture.exe"):
    source = json.loads((histories / "inputs.json").read_bytes())
    inputs = dict(
        lighting="scene-sun-and-local-lights",
        fixture=fixture_digest(DEFAULT_FIXTURE),
        seed=SEED,
        event_frame=EVENT,
        history_denom=192,
        masks={v: digest(OUT / f"masks-{v}.bin") for v in VIEWS},
    )
    if any(source.get(k) != val for k, val in inputs.items()):
        raise ValueError("checkpoint scene or sampling setup differs")
    checkpoints = {}
    for view in VIEWS:
        for _, initial in STEPS:
            name = f"{view}-{initial}"
            folder = histories / name
            stamp = folder / "verified.json"
            record = json.loads(stamp.read_bytes())
            expected = dict(
                view=view,
                op=f"alpha-{initial}",
                denominator=192,
                indirect=False,
                restored=None,
                seed=SEED,
            )
            if record["input"] != expected or any(
                digest(folder / n) != record["files"][n]
                for n in (*SAVED, *(f"frame-{i}.hdr" for i in PRE))
            ):
                raise ValueError(f"checkpoint or lead-in changed: {name}")
            checkpoints[name] = digest(stamp)
    return dict(
        **inputs,
        binary=digest(binary),
        checkpoints=checkpoints,
        updates=UPDATES,
        track=TRACK,
        hold=HOLD,
        cases=CASES,
    )


def capture(folder, history, view, step, denom, curve):
    folder.mkdir(parents=True, exist_ok=True)
    stamp = folder / "verified.json"
    spec = dict(
        history=digest(history / "verified.json"),
        view=view,
        step=step,
        denom=denom,
        curve=curve,
    )
    if stamp.exists():
        record = json.loads(stamp.read_bytes())
        if record["input"] != spec:
            raise ValueError(f"capture inputs changed: {folder}")
        return record
    print(f"Capture {folder.parent.name}/{folder.name}", flush=True)
    env = {
        **os.environ,
        "STATIC180_VALIDATE": "1",
        "STATIC180_CURVE": str(curve),
        "STATIC180_HISTORY_DENOM": str(denom),
    }
    env.pop("STATIC180_INDIRECT", None)
    with (folder / "run.log").open("w") as log:
        proc = subprocess.run(
            [
                BASE / "capture.exe",
                DEFAULT_FIXTURE,
                view,
                str(SEED),
                "16",
                f"alpha-{step}",
                folder,
                history,
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            env=env,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if proc.returncode:
        raise RuntimeError((folder / "run.log").read_text(errors="replace")[-2500:])
    ages = [
        np.fromfile(folder / f"age-{i}.bin", "<u4") for i in (EVENT, EVENT + TRACK - 1)
    ]
    first, last = ages
    if (
        any(len(a) != PROBES * 64 for a in ages)
        or first.max() != 1
        or last.max() != UPDATES
        or np.any(first > last)
    ):
        raise ValueError(f"invalid observed-frame ages: {folder}")
    frames = {}
    for i in range(EVENT, END):
        path = folder / f"frame-{i}.hdr"
        if path.stat().st_size != 8 * SHAPE[0] * SHAPE[1]:
            raise ValueError(f"incomplete HDR: {path}")
        frames[str(i)] = digest(path)
    record = dict(
        input=spec,
        frames=frames,
        age_histogram=np.bincount(last).tolist(),
        changed_hold_frames=sum(
            frames[str(i)] != frames[str(EVENT + TRACK - 1)]
            for i in range(EVENT + TRACK, END)
        ),
    )
    write_json(stamp, record)
    return record


def montage(path, view, histories, shots):
    height, width = SHAPE
    header = 34
    font = ImageFont.load_default(size=19)

    def frames():
        for step, initial in STEPS:
            previous = [None] * len(CASES)
            tiles = [None] * len(CASES)
            for i in range(PRE.start, END):
                canvas = Image.new("RGB", (3 * width, 2 * (height + header)))
                draw = ImageDraw.Draw(canvas)
                if i < EVENT:
                    common = Image.fromarray(pixels(histories / f"{view}-{initial}", i))
                for idx, (folder, record) in enumerate(shots[step]):
                    if i >= EVENT:
                        expected = record["frames"][str(i)]
                        if digest(folder / f"frame-{i}.hdr") != expected:
                            raise ValueError(f"source changed: {folder} frame {i}")
                        if previous[idx] != expected:
                            tiles[idx] = Image.fromarray(pixels(folder, i))
                            previous[idx] = expected
                    x, y = (idx % 3) * width, (idx // 3) * (height + header)
                    canvas.paste(common if i < EVENT else tiles[idx], (x, y + header))
                    phase = (
                        "before"
                        if i < EVENT
                        else ("fixed" if i >= EVENT + TRACK else "tracking")
                    )
                    draw.text(
                        (x + 8, y + 4),
                        f"{idx+1}     Light {step}     {(i-EVENT)/FPS:+.2f} s     {phase}",
                        font=font,
                        fill="white",
                    )
                yield canvas

    with TemporaryDirectory(dir=path.parent) as tmp:
        draft = Path(tmp) / path.name
        encode(draft, frames(), len(STEPS) * (END - PRE.start))
        draft.replace(path)


def screen(histories):
    signature = checked_inputs(histories)
    key = hashlib.sha256(json.dumps(signature, sort_keys=True).encode()).hexdigest()[
        :12
    ]
    root = BASE / f"screen-{key}"
    clips = root / "clips"
    clips.mkdir(parents=True, exist_ok=True)
    write_json(root / "inputs.json", signature)
    private = root / "private-key.json"
    if not private.exists():
        write_json(private, secrets.SystemRandom().sample(CASES, len(CASES)))
    order = [tuple(case) for case in json.loads(private.read_bytes())]
    if sorted(order) != CASES:
        raise ValueError("unexpected anonymous assignments")
    results = {}
    for view in VIEWS:
        shots = {step: [] for step, _ in STEPS}
        for n, (denom, curve) in enumerate(order, 1):
            for step, initial in STEPS:
                folder = root / f"{view}-{n}" / step
                record = capture(
                    folder, histories / f"{view}-{initial}", view, step, denom, curve
                )
                shots[step].append((folder, record))
        path = clips / f"{view}.mp4"
        print(f"Encode {path}", flush=True)
        montage(path, view, histories, shots)
        results[view] = dict(
            mp4=digest(path),
            changed_hold_frames={
                step: [record["changed_hold_frames"] for _, record in seq]
                for step, seq in shots.items()
            },
        )
        write_json(root / "results.json", results)
        print(path, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--histories", type=Path)
    histories = parser.parse_args().histories or screen_root(screen_inputs())
    screen(histories.resolve())
