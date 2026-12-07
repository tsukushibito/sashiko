"""Blind, constant-gain first-second screen after actual panel light steps."""

import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from boundary import read_hdr
from decay_screen import blind_order, encode, pixels
from flicker_study import VIEWS, masks
from frame_history import PROBES
from run import DEFAULT_FIXTURE, OUT, ROOT, SHAPE, Y, digest, fixture_digest, write_json
from study import SAVED

BASE = OUT.parent / "initial-alpha"
EVENT = 4096
FPS = 60
PRE = range(EVENT - FPS, EVENT)
POST = range(EVENT, EVENT + FPS)
BASELINE = range(EVENT - FPS - 12, EVENT - FPS)
SEED = 73


def capture(dest, view, op, denom, checkpoint, checkpoint_hashes=None, indirect=False):
    prepare = op in ("alpha-lit", "alpha-dark")
    frames = [*BASELINE, *PRE] if prepare else POST
    spec = dict(
        view=view,
        op=op,
        denominator=denom,
        indirect=indirect,
        restored=checkpoint_hashes,
        seed=SEED,
    )
    dest.mkdir(exist_ok=True, parents=True)
    stamp = dest / "verified.json"
    if stamp.exists():
        saved = json.loads(stamp.read_bytes())
        if saved["input"] != spec or any(
            digest(dest / n) != v for n, v in saved["files"].items()
        ):
            raise ValueError(f"capture inputs or files changed: {dest}")
        return saved
    print(f"{view} {dest.name} {op}", flush=True)
    env = {
        **os.environ,
        "STATIC180_VALIDATE": "1",
        "STATIC180_HISTORY_DENOM": str(denom),
    }
    env.pop("STATIC180_INDIRECT", None)
    if indirect:
        env["STATIC180_INDIRECT"] = "1"
    with (dest / "run.log").open("w") as log:
        proc = subprocess.run(
            [
                BASE / "capture.exe",
                DEFAULT_FIXTURE,
                view,
                str(SEED),
                "16",
                op,
                dest,
                checkpoint,
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            env=env,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if proc.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-2500:])
    files = [*SAVED, "lighting-model"] if prepare else []
    if prepare and digest(dest / "previous.hdr") != digest(
        dest / f"frame-{EVENT-1}.hdr"
    ):
        raise ValueError("checkpoint image differs from the last pre-change frame")
    for i in frames:
        read_hdr(dest, i)
        files.append(f"frame-{i}.hdr")
    last = frames[-1]
    counter = f"counts-{last}.bin"
    files.append(counter)
    # The totals buffer is a 180-frame ring. The whole post-event second fits.
    rows = np.fromfile(dest / counter, "<u4").reshape(180, 16)[
        np.array(frames) % 180, 9:
    ]
    if (rows[:, 2] > PROBES * 16).any() or not rows[:, 2].any():
        raise ValueError("invalid fixed-16 static-ray counts")
    record = dict(
        input=spec,
        files={n: digest(dest / n) for n in files},
        static_rays=rows[:, 2].tolist(),
        dynamic_rays=rows[:, 3].tolist(),
    )
    write_json(stamp, record)
    return record


def luminance(folder, frames, regions):
    series = {name: [] for name in regions}
    for i in frames:
        hdr = read_hdr(folder, i)
        for name, mask in regions.items():
            series[name].append(float((hdr[mask] @ Y).mean()))
    return series


def response(series, before, target):
    result = {}
    for name, values in series.items():
        a, b = before[name], target[name]
        if abs(b - a) <= 1e-10:
            raise ValueError(f"no measurable lighting step for {name}")
        progress = (np.array(values) - a) / (b - a)
        crossings = np.flatnonzero(progress >= 0.9)
        result[name] = dict(
            before=a,
            target=b,
            linear_luminance=values,
            fraction_after_one_second=float(progress[-1]),
            first_t90_seconds=(int(crossings[0]) + 1) / FPS if len(crossings) else None,
        )
    return result


def movie(path, histories, dest):
    h, w = SHAPE

    def frames():
        for i in [*PRE, *POST]:
            pair = Image.new("RGB", (2 * w, h + 24))
            draw = ImageDraw.Draw(pair)
            for side, (step, initial) in enumerate((("off", "lit"), ("on", "dark"))):
                folder = histories[initial] if i < EVENT else dest / step
                pair.paste(Image.fromarray(pixels(folder, i)), (side * w, 24))
                draw.text(
                    (side * w + 4, 4),
                    f"Light {step}   {(i-EVENT)/FPS:+.2f} s",
                    fill="white",
                )
            yield pair

    with TemporaryDirectory(dir=path.parent) as tmp:
        output = Path(tmp) / path.name
        encode(output, frames(), len(PRE) + len(POST))
        output.replace(path)


def screen_inputs():
    return dict(
        lighting="scene-sun-and-local-lights",
        binary=digest(BASE / "capture.exe"),
        fixture=fixture_digest(DEFAULT_FIXTURE),
        masks={v: digest(OUT / f"masks-{v}.bin") for v in VIEWS},
        seed=SEED,
        event_frame=EVENT,
        history_denom=192,
        source=digest(Path(__file__)),
    )


def screen_root(signature):
    key = hashlib.sha256(json.dumps(signature, sort_keys=True).encode()).hexdigest()[
        :12
    ]
    return BASE / f"screen-{key}"


def screen(denoms):
    signature = screen_inputs()
    root = screen_root(signature)
    root.mkdir(exist_ok=True)
    write_json(root / "inputs.json", signature)
    batch = root / ("round-" + "-".join(map(str, denoms)))
    clips = batch / "clips"
    clips.mkdir(parents=True, exist_ok=True)
    orders = blind_order(batch, {v: denoms for v in VIEWS})
    results = {}
    for view in VIEWS:
        regions = masks(view)
        histories, hashes, means = {}, {}, {}
        for initial in ("lit", "dark"):
            folder = root / f"{view}-{initial}"
            record = capture(folder, view, f"alpha-{initial}", 192, folder)
            histories[initial] = folder
            hashes[initial] = {n: record["files"][n] for n in SAVED}
            means[initial] = {
                n: float(np.mean(x))
                for n, x in luminance(folder, BASELINE, regions).items()
            }
        for num, denom in enumerate(orders[view], 1):
            label = f"{view}-{num}"
            dest = batch / label
            steps = {}
            for step, initial, target in (
                ("off", "lit", "dark"),
                ("on", "dark", "lit"),
            ):
                for indirect in (False, True):
                    folder = dest / (step + "-indirect" if indirect else step)
                    capture(
                        folder,
                        view,
                        f"alpha-{step}",
                        denom,
                        histories[initial],
                        hashes[initial],
                        indirect,
                    )
                steps[step] = response(
                    luminance(folder, POST, regions), means[initial], means[target]
                )
            path = clips / f"{label}.mp4"
            movie(path, histories, dest)
            results[label] = dict(denominator=denom, mp4=digest(path), steps=steps)
        for initial, folder in histories.items():
            if any(digest(folder / n) != v for n, v in hashes[initial].items()):
                raise ValueError("shared checkpoint changed during capture")
    write_json(batch / "results.json", results)
    print(clips, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--denominators", type=int, nargs="+", default=[192, 128, 64, 32, 16]
    )
    ds = parser.parse_args().denominators
    if len(set(ds)) != len(ds) or any(not 1 <= d < 2**32 for d in ds):
        parser.error("expected distinct positive uint32 denominators")
    screen(ds)
