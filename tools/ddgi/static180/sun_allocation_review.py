"""Relate the receiver's gather taps to observations and compose blind HDR comparisons."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory

import av
import numpy as np
from PIL import Image, ImageDraw

from boundary import read_hdr
from decay_screen import encode
from flicker_study import invoke
from frame_history import PROBES
from initial_alpha import EVENT, FPS, PRE
from natural_movies import mean_reference
from run import OUT, SHAPE, Y, digest, display, write_json


def receiver_mask(view):
    flags = np.fromfile(OUT / f"masks-{view}.bin", "<u4").reshape(SHAPE)
    return flags & (1 if view == "gallery" else 4) != 0


def observation_report(view, folder):
    taps = folder / "taps"
    taps.mkdir(exist_ok=True)
    (taps / "jobs.txt").write_text(
        "".join(f"180 180 0 0 {PROBES} {i}\n" for i in range(8))
    )
    uniform = np.fromfile(folder / "uniform-180.bin", "<u4")
    if uniform[3] != 1 or uniform[156:159].any():
        raise ValueError("receiver needs a stationary single grid")
    invoke(
        view, "replay", taps, folder, OUT.parent / "sun-allocation/tap-build/receiver"
    )
    mask = receiver_mask(view)
    coverage = np.zeros(mask.sum())
    weights = np.zeros(PROBES)
    for i in range(8):
        info = read_hdr(taps, 180 + i)[mask]
        ids = (info[:, 0] + 256 * info[:, 1]).astype(int)
        w = info[:, 2]
        valid = (w > 0) & (ids >= 0) & (ids < PROBES)
        coverage[valid] += w[valid]
        weights += np.bincount(ids[valid], weights=w[valid], minlength=PROBES)
    if (abs(coverage - 1) < 0.005).mean() < 0.95:
        raise ValueError("insufficient receiver tap coverage")
    selected = np.flatnonzero(weights)
    data = dict(probes=selected, weights=weights[selected])
    for n in (1, 16, 60, 960, 3600):
        first, counts = np.fromfile(folder / f"bins-{EVENT+n-1}.bin", "<u4").reshape(
            2, PROBES, 64
        )
        if (first > n).any() or np.any((counts == 0) != (first == 0)):
            raise ValueError("inconsistent first observation frame")
        data[f"counts_{n}"] = counts[selected]
        if n == 3600:
            data["first_frame_after_switch"] = first[selected]
    np.savez_compressed(folder / "receiver-observations.npz", **data)


def compose(root, view, step, before, after, folders):
    h, w = SHAPE
    width = w * len(folders)
    mask = receiver_mask(view)
    reference = mean_reference(after) @ Y
    initial = float((mean_reference(before) @ Y)[mask].mean())
    goal = float(reference[mask].mean())
    if abs(goal - initial) < 1e-8:
        raise ValueError("receiver region shows no light change")
    # The screen explicitly compares against the previously approved off footage.
    if step == "off":
        approved = OUT.parent / "natural-curves/sun-73"
        key = json.loads((approved / "private-key.json").read_bytes())
        index = next(i for i, p in enumerate(folders) if p.name.endswith("-native"))
        folders[index] = approved / f"{view}-off-{key[view].index(1)+1}"
    series = [[] for _ in folders]
    representative = {}

    def frames():
        for index in range(PRE.start, EVENT + 3600):
            common = read_hdr(before, index) if index < EVENT else None
            image = Image.new("RGB", (width, h + 32))
            draw = ImageDraw.Draw(image)
            for i, folder in enumerate(folders):
                hdr = common if common is not None else read_hdr(folder, index)
                tile = display(hdr)
                if index >= EVENT:
                    light = hdr @ Y
                    residual = light - reference
                    blocks = residual.reshape(h // 12, 12, w // 12, 12).mean(
                        axis=(1, 3)
                    )
                    series[i].append(
                        [
                            float(light[mask].mean()),
                            float(blocks.std()),
                            float(residual[mask].std()),
                        ]
                    )
                image.paste(Image.fromarray(tile), (i * w, 32))
                draw.text(
                    (i * w + 8, 5), f"{i+1}   {step}   {(index-EVENT)/FPS:+.2f} s"
                )
                if index in (PRE.start, EVENT, EVENT + 59, EVENT + 959, EVENT + 3599):
                    representative[index - PRE.start, i] = tile
            yield image

    clips = root / "clips"
    clips.mkdir(exist_ok=True)
    path = clips / f"{view}-{step}.mp4"
    with TemporaryDirectory(dir=clips) as tmp:
        draft = Path(tmp) / path.name
        encode(draft, frames(), 3660)
        with av.open(str(draft)) as movie:
            for n, frame in enumerate(movie.decode(video=0)):
                if (n, 0) not in representative:
                    continue
                pixels = frame.to_ndarray(format="rgb24")[32:].astype(float)
                for i in range(len(folders)):
                    err = np.abs(pixels[:, i * w : (i + 1) * w] - representative[n, i])
                    if err.mean() > 3:
                        raise ValueError(
                            f"decoded panel differs from source: frame {n}, panel {i+1}"
                        )
        draft.replace(path)
    results = []
    for rows in series:
        progress = (np.asarray(rows)[:, 0] - initial) / (goal - initial)
        reached = np.flatnonzero(progress >= 0.9)
        results.append(
            dict(t90=float(reached[0] / FPS) if reached.size else None, series=rows)
        )
    write_json(
        root / f"{view}-{step}.json",
        dict(
            mp4=digest(path),
            fps=FPS,
            frames=3660,
            initial=initial,
            goal=goal,
            columns=["roi_mean_y", "block_error_std", "roi_error_std"],
            panels=results,
        ),
    )
