"""Measure the Sponza gallery step response. Run build.py --sun-hybrid first."""

import argparse
import hashlib
import json
from collections import deque
from pathlib import Path
import zipfile

import av
import numpy as np
from PIL import Image, ImageDraw

from build import EVIDENCE
from decay_screen import encode
from run import SHAPE, Y, digest, display, fixture_digest, write_json
from sun_hybrid_gpu import BASE, DEFAULT_FIXTURE, FULL, PROBES, quotas, renderer

WEIGHTS = Y.astype("f4")
TARGET = 654578
WINDOW = 120
STEPS = 240


def block_sum(values):
    return values.reshape(37, 12, 48, 12).sum(axis=(1, 3), dtype="f8")


class Region:
    def __init__(self, mask):
        self.mask = mask
        cnt = block_sum(mask)
        self.keep = cnt >= 72
        self.divisor = np.maximum(cnt, 1)

    def means(self, image):
        return block_sum(image * self.mask) / self.divisor


def surfaces(checkpoint, seed, index):
    with zipfile.ZipFile(EVIDENCE / "ddgi-adaptive-sampling-evidence.zip") as archive:
        ceiling = (
            np.frombuffer(archive.read("capture/src/masks.bin"), "u1").reshape(SHAPE)
            & 64
        ) != 0
    wall = np.zeros(SHAPE, bool)
    with renderer(seed, checkpoint, taps=True) as frame:
        for tap in range(8):
            _, _, image = frame(index, 10 | ((24 + tap) << 4))
            normal = image[:, :, :3].astype("f4")
            norm = np.linalg.norm(normal, axis=2)
            wall |= (norm > 0.98) & (norm < 1.02) & (np.abs(normal[:, :, 1]) < 0.2)
    if not wall.any() or not ceiling.any():
        raise ValueError("missing wall or ceiling receiver mask")
    return wall | ceiling


def clip(path, frames):
    encode(path, (Image.fromarray(x) for x in frames), len(frames))


def geometry(folder, seed):
    path = folder / "geometry"
    path.mkdir(exist_ok=True)
    with renderer(seed, save=path, validate=True) as frame:
        q = np.full(PROBES, 12, "u1")
        for i in range(48):
            counts, _, _ = frame(i, 1 | (4 if i == 47 else 0), q)
        if not (counts[:, 0] == 32).all() or not (counts[:, 2] == 12).any():
            raise ValueError("invalid GPU ray counters")
    mask = surfaces(path, seed, 47)
    np.savez_compressed(folder / "geometry.npz", mask=mask)
    return Region(mask)


def reference(folder, seed, dark, region, *, executable=None, flags=0, initial=None,
              window=WINDOW):
    path = folder / ("dark" if dark else "lit")
    path.mkdir(exist_ok=True)
    previous = None
    dark_ref = None if dark else dict(np.load(folder / "dark/reference.npz"))
    recent = deque(maxlen=60)
    with renderer(seed, initial or folder / "geometry", path, executable=executable) as frame:
        for i in range(48, 48 + 4096):
            phase = (i - 48) % window
            save = phase == window - 1
            counts, _, rgba = frame(i, flags | int(dark) | 2 | (4 if save else 0))
            rgb = rgba[:, :, :3].astype("f4")
            if phase == 0:
                total = np.zeros((*SHAPE, 3), "f8")
            total += rgb
            recent.append(display(rgb))
            if not save:
                continue
            mean = (total / window).astype("f4")
            code = region.means(display(mean) @ WEIGHTS)
            if previous is not None:
                error = np.abs(code - previous)
                fraction = float(np.mean(error[region.keep] <= 1))
                scored = fraction
                if dark_ref is not None:
                    eligible = region.keep & (abs(code - dark_ref["display"]) >= 3)
                    if not eligible.any():
                        continue
                    scored = min(np.mean(error[eligible] <= 1), np.mean(dark_ref["error"][eligible] <= 1))
                print(path.name, i + 1, "stable fraction (all, scored)", fraction, scored, flush=True)
                if min(fraction, scored) >= 0.95:
                    np.savez_compressed(
                        path / "reference.npz",
                        linear=region.means(mean @ WEIGHTS),
                        display=code,
                        error=error,
                        index=i,
                        valid=counts[:, 2] != 0,
                        guide=counts[:, 7].copy().view("<f4"),
                    )
                    clip(path / "before.mp4", recent)
                    return
            previous = code
    raise RuntimeError("high-budget endpoint not stable within 4096 frames")


def measure(folder, seed, step, mode, target, region, *, executable=None, output=None,
            flags=0, checkpoint=None, post_only=False, warmup=0):
    path = output or folder / f"{step}-{mode}-{target}"
    path.mkdir(exist_ok=True)
    before = folder / ("dark" if step == "on" else "lit")
    after = folder / ("lit" if step == "on" else "dark")
    initial, goal = [dict(np.load(p / "reference.npz")) for p in (before, after)]
    valid, guide = initial["valid"], initial["guide"]
    count = int(valid.sum())
    if not count or not np.isfinite(guide).all():
        raise ValueError("invalid probe guide")
    start = int(initial["index"]) + 1
    if target and target < 32 * PROBES + count:
        return None
    debt, overhead, cost = 0.0, 32 * PROBES, (1.0 if step == "off" else 1.4)
    linear, shown, ms, rays, observed = [], [], [], [], []
    movie = path / "after.mp4"
    with renderer(seed, checkpoint or before, path, executable=executable) as frame, av.open(str(movie), "w") as video:
        stream = video.add_stream("libx264", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "yuv420p"
        stream.options = {"crf": "10", "preset": "fast"}
        for phase in range(warmup + STEPS):
            i = phase - warmup
            q = (
                quotas(
                    valid, guide, (target + debt - overhead) / cost, mode == "wall", phase
                )
                if target
                else FULL
            )
            snapshot = i == 179
            counts, elapsed, image = frame(
                start + phase, flags | int(step == "off") | (2 if i >= 0 else 0) | (4 if snapshot else 0), q
            )
            total = counts[:, :7].sum(axis=0).astype("i8")
            actual = counts[:, 2]
            if not np.array_equal(actual[valid], q[valid]) or np.any(actual[~valid]):
                raise ValueError(
                    "probe classification or executed quota changed after restore"
                )
            if target:
                overhead = total[[0, 1, 3, 4, 6]].sum()
                cost = 1 + total[5] / max(1, total[2])
                debt += target - total.sum()
            if i < 0:
                continue
            rgb = image[:, :, :3].astype("f4")
            pixels = display(rgb)
            linear.append(region.means(rgb @ WEIGHTS))
            shown.append(region.means(pixels @ WEIGHTS))
            rays.append(total)
            ms.append(elapsed)
            observed.append(actual.astype("u1"))
            if post_only or i < 180:
                for packet in stream.encode(
                    av.VideoFrame.from_ndarray(pixels, format="rgb24")
                ):
                    video.mux(packet)
        for packet in stream.encode():
            video.mux(packet)
    merged = path / "review.mp4"

    def sequence():
        for file in (before / "before.mp4", movie):
            with av.open(str(file)) as source:
                yield from (f.to_image() for f in source.decode(video=0))

    if post_only:
        movie.replace(merged)
    else:
        encode(merged, sequence(), 240)
        movie.unlink()
    np.savez_compressed(
        path / "series.npz",
        linear=linear,
        shown=shown,
        ms=ms,
        rays=rays,
        observed=observed,
        valid=valid,
    )
    return path


def score(path, folder, step, region):
    a, b = [
        dict(np.load(folder / p / "reference.npz"))
        for p in (("dark", "lit") if step == "on" else ("lit", "dark"))
    ]
    data = dict(np.load(path / "series.npz"))
    delta = b["linear"] - a["linear"]
    mask = region.keep & (abs(b["display"] - a["display"]) >= 3) & (abs(delta) > 1e-8)
    if not mask.any():
        raise ValueError("no responsive blocks")
    progress = (data["linear"][:, mask] - a["linear"][mask]) / delta[mask]
    progress_windows = np.lib.stride_tricks.sliding_window_view(
        progress >= 0.9, 6, axis=0
    )
    hit = progress_windows.all(axis=-1)
    first = np.where(hit.any(axis=0), hit.argmax(axis=0) + 1, STEPS + 1)
    accuracy = abs(progress[179] - 1)
    swing = np.ptp(data["shown"][180:240, mask], axis=0)

    # Unreached values rank after the full four-second measurement window.
    def t90(p):
        value = int(np.percentile(first, p, method="higher"))
        return value / 60 if value <= STEPS else None

    flat = np.flatnonzero(mask)
    slowest = np.flatnonzero(first == first.max())
    worst = int(flat[slowest[np.argmax(accuracy[slowest])]])
    obs = data["observed"][:, data["valid"]]
    seen = obs > 0
    gaps = np.zeros(obs.shape[1], int)
    longest = gaps.copy()
    for row in seen:
        gaps = np.where(row, 0, gaps + 1)
        longest = np.maximum(longest, gaps)
    np.savez_compressed(
        path / "probe-stats.npz",
        ids=np.flatnonzero(data["valid"]),
        first=np.where(seen.any(axis=0), seen.argmax(axis=0) + 1, 0),
        first_second=obs[:60].sum(axis=0),
        longest_gap=longest,
    )
    image = np.zeros((37, 48, 3), "u1")
    value = np.minimum(first, 180) / 180.0
    image[mask] = np.column_stack(
        (255 * value, 255 * (1 - value), np.zeros_like(value))
    )
    image.reshape(-1, 3)[flat[first > STEPS]] = [255, 0, 255]
    Image.fromarray(image).resize((576, 444), Image.Resampling.NEAREST).save(
        path / "t90.png"
    )
    totals = data["rays"].sum(axis=1)
    result = dict(
        blocks=int(mask.sum()),
        t90_median=t90(50),
        t90_p95=t90(95),
        unreached=float(np.mean(first > STEPS)),
        within3=float(np.mean(first <= 180)),
        accurate=float(np.mean(accuracy <= 0.1)),
        stable=float(np.mean(swing <= 2)),
        error_p95=float(np.percentile(accuracy, 95)),
        swing_p95=float(np.percentile(swing, 95)),
        worst_block_xy=[worst % 48, worst // 48],
        worst_error=float(accuracy.max()),
        rays_mean=float(totals.mean()),
        rays_first60=float(totals[:60].mean()),
        gpu_ms=float(np.median(data["ms"])),
        active=int(obs.shape[1]),
    )
    result["numeric_pass"] = (
        min(result[k] for k in ("within3", "accurate", "stable")) >= 0.95
    )
    write_json(path / "result.json", result)
    print(path.name, result, flush=True)
    return result


def compare(folder, step, target, paths, *, labels=("Uniform", "Wall weighted"), movie=None,
            light="Sun", before_frames=60):
    def frames():
        with av.open(str(paths[0] / "review.mp4")) as a, av.open(
            str(paths[1] / "review.mp4")
        ) as b:
            for i, (left, right) in enumerate(
                zip(a.decode(video=0), b.decode(video=0), strict=True)
            ):
                image = Image.new("RGB", (2 * SHAPE[1], SHAPE[0] + 28))
                draw = ImageDraw.Draw(image)
                for n, (label, f) in enumerate(
                    zip(labels, (left, right), strict=True)
                ):
                    image.paste(f.to_image(), (n * SHAPE[1], 28))
                    draw.text(
                        (n * SHAPE[1] + 8, 6),
                        f"{label}   {light} {step.upper()}   {(i-before_frames)/60:+.2f} s",
                    )
                yield image

    encode(movie or folder / f"gallery-{step}-{target}.mp4", frames(), 240)


def diagnose(path, seed, region, initial_index):
    result = json.loads((path / "result.json").read_bytes())
    x, y = result["worst_block_xy"]
    with renderer(seed, path, taps=True) as frame:
        weights = np.zeros(PROBES)
        crop = np.s_[y * 12 : (y + 1) * 12, x * 12 : (x + 1) * 12]
        for corner in range(8):
            _, _, image = frame(initial_index + 180, 10 | corner << 4)
            v = image[crop].astype("f4")
            ids = (v[:, :, 0] + 256 * v[:, :, 1]).astype(int)
            w = v[:, :, 2] * region.mask[crop]
            live = (w > 0) & (ids >= 0) & (ids < PROBES)
            weights += np.bincount(ids[live], weights=w[live], minlength=PROBES)
    if weights.sum() <= 0:
        raise ValueError("missing receiver taps for worst block")
    data = dict(np.load(path / "series.npz"))
    write_json(
        path / "worst-probes.json",
        [
            dict(
                probe=int(p),
                share=float(weights[p] / weights.sum()),
                rays_first_second=int(data["observed"][:60, p].sum()),
            )
            for p in np.flatnonzero(weights)
        ],
    )
    # These states exist only to identify the receiver's probes.
    for i in (1, 3, 4):
        (path / f"state-{i}").unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=73)
    parser.add_argument("--target", type=int, default=TARGET)
    args = parser.parse_args()
    if args.target <= 0:
        parser.error("--target must be a positive actual-ray budget")
    manifest = dict(
        seed=args.seed,
        fixture=fixture_digest(DEFAULT_FIXTURE),
        capture=digest(BASE / "capture.exe"),
        receiver=digest(BASE / "receiver/capture.exe"),
        analysis=digest(Path(__file__)),
        transport=digest(Path(__file__).with_name("sun_hybrid_gpu.py")),
    )
    stamp_id = hashlib.sha256(json.dumps(manifest, sort_keys=True).encode()).hexdigest()[:12]
    folder = BASE / f"gallery-{args.seed}-{stamp_id}"
    folder.mkdir(exist_ok=True)
    stamp = folder / "inputs.json"
    if stamp.exists() and json.loads(stamp.read_bytes()) != manifest:
        raise ValueError("experiment inputs changed; select a fresh output directory")
    write_json(stamp, manifest)
    if (folder / "geometry.npz").exists():
        region = Region(np.load(folder / "geometry.npz")["mask"])
    else:
        region = geometry(folder, args.seed)
    for dark in (True, False):
        p = folder / ("dark" if dark else "lit")
        if not ((p / "reference.npz").exists() and (p / "before.mp4").exists()):
            reference(folder, args.seed, dark, region)
    both = True
    while both:
        passed = {"uniform": True, "wall": True}
        for step in ("on", "off"):
            paths = []
            for mode in passed:
                path = folder / f"{step}-{mode}-{args.target}"
                if not (path / "series.npz").exists():
                    path = measure(folder, args.seed, step, mode, args.target, region)
                if path is None:
                    print(
                        "Budget below classification plus active probe floor",
                        args.target,
                    )
                    return
                r = score(path, folder, step, region)
                passed[mode] &= r["numeric_pass"]
                before = "dark" if step == "on" else "lit"
                if not (path / "worst-probes.json").exists():
                    diagnose(
                        path,
                        args.seed,
                        region,
                        int(np.load(folder / before / "reference.npz")["index"]),
                    )
                paths.append(path)
            results = [json.loads((p / "result.json").read_bytes()) for p in paths]
            for key in ("rays_first60", "rays_mean"):
                if (
                    any(
                        abs(r[key] - args.target) > args.target * 0.001 for r in results
                    )
                    or abs(results[0][key] - results[1][key]) > args.target * 0.001
                ):
                    raise ValueError(f"actual ray budget mismatch: {key}: {results}")
            compare(folder, step, args.target, paths)
        both = any(passed.values())
        if both:
            args.target //= 2
        else:
            for step in ("on", "off"):
                path = measure(folder, args.seed, step, "reference", 0, region)
                score(path, folder, step, region)
                before = "dark" if step == "on" else "lit"
                diagnose(
                    path,
                    args.seed,
                    region,
                    int(np.load(folder / before / "reference.npz")["index"]),
                )


if __name__ == "__main__":
    main()
