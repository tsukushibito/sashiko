"""Compare directional MSME and its observation-driven hold on identical sun transitions."""

import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

import av
import numpy as np
from PIL import Image, ImageDraw

from decay_screen import encode
from ea_history import PREFIX
from ea_ratio_audit import check_update
from run import DEFAULT_FIXTURE, SHAPE, digest, display, fixture_digest, write_json
from sun_hybrid import Region, TARGET, WEIGHTS
import sun_hybrid_gpu as gpu


def stats(checkpoint, mode="r", stride=4):
    return np.memmap(
        checkpoint / "state-3",
        "<f4",
        mode,
        offset=PREFIX,
        shape=(gpu.PROBES, 36, stride, 4),
    )


def snapshot(state, index, hold_age):
    monitor = state[:, :, 3]
    updated = monitor[:, :, 3] == index + 1
    held = monitor[:, :, 0] == hold_age
    if not updated.any() or np.any(state[:, :, 0, 3][held] != 0):
        raise ValueError("missing observations or nonzero held gain")
    return dict(
        held=int(held.sum()),
        total=held.size,
        updated=int(updated.sum()),
        wakes=int(monitor[:, :, 2].sum()),
    )


def response(series):
    values = np.array(series)
    reached = np.lib.stride_tricks.sliding_window_view(values >= 0.9, 6, axis=0).all(-1)
    return dict(
        blocks=values.shape[1],
        reached=int(reached.any(axis=0).sum()),
        accurate=int((abs(values[-1] - 1) <= 0.1).sum()),
        p95_error=float(np.percentile(abs(values[-1] - 1), 95)),
    )


def capture(exe, checkpoint, refs, region, view, warm, name, seed, cache, stack,
            *, short_display=False, shaded_endpoints=None):
    dark, lit = refs
    valid = dark["valid"]
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3)
    delta = lit["linear"] - dark["linear"]
    mask &= abs(delta) > 1e-8
    first = int(dark["index"]) + 1
    ratio = name == "Ratio"
    movie = cache / f"{view}-{name}.mkv"
    video = stack.enter_context(av.open(str(movie), "w")) if warm else None
    if video:
        stream = video.add_stream("ffv1", rate=60)
        stream.width, stream.height = SHAPE[::-1]
        stream.pix_fmt = "bgr0"
    report = {}
    endpoints = {}
    tail = []
    previous = None
    wake_alpha = []
    next_alpha = []
    last_wake = None
    with gpu.renderer(seed, checkpoint, cache, executable=exe, validate=True) as frame:
        for phase, count, base in (
            ("dark", warm, first),
            ("on", 600 if warm else 180, first + 600),
            ("off", 180 if warm else 0, first + 1200),
        ):
            if not count:
                continue
            debt, overhead, cost = 0.0, 32 * gpu.PROBES, 1.4
            ray_hash = hashlib.sha256()
            first_three = []
            for i in range(count):
                index = base + i
                q = gpu.quotas(
                    valid, dark["guide"], (TARGET + debt - overhead) / cost, False, i
                )
                clip = warm and phase != "dark" and (i < 180 or i >= 540)
                score = view == "gallery" and phase != "dark" and (i < 180 or i >= 540)
                early = (
                    ratio and warm and view == "gallery" and phase == "on" and i < 32
                )
                audit = name != "EA" and (i in (count - 1, 179, 539) or early)
                flags = int(phase != "on") | (2 if score else 0) | (4 if audit else 0)
                counts, _, hdr = frame(index, flags, q)
                if not np.array_equal(counts[:, 2], q):
                    raise ValueError("executed ray quota differs from plan")
                ray_hash.update(counts[:, :7].tobytes())
                total = counts[:, :7].sum(axis=0).astype("i8")
                overhead = total[[0, 1, 3, 4, 6]].sum()
                cost = 1 + total[5] / max(1, total[2])
                debt += TARGET - total.sum()
                if audit:
                    five_records = ratio or short_display
                    state = stats(cache, stride=5 if five_records else 4)[valid]
                    row = snapshot(state, index, 64 if five_records else 96)
                    if ratio:
                        age = state[:, :, 3, 0]
                        peak = state[:, :, 4, 3]
                        for threshold in (0.5, 0.9):
                            high = peak >= threshold
                            row[f"peak_{threshold}"] = dict(
                                total=int(high.sum()),
                                decaying=int((high & (age > 0) & (age < 64)).sum()),
                                held=int((high & (age == 64)).sum()),
                            )
                    if early:
                        actual, waking, updated = check_update(previous, state, index)
                        wake_alpha.append(actual[waking])
                        if last_wake is None:
                            last_wake = np.zeros_like(waking)
                        next_alpha.append(actual[last_wake & updated])
                        last_wake = (last_wake & ~updated) | waking
                    if (
                        ratio
                        and warm
                        and view == "gallery"
                        and (early or (phase == "dark" and i == 599))
                    ):
                        previous = state
                    report[f"{phase}_{i+1}"] = row
                if score:
                    rgb = hdr[:, :, :3].astype("f4")
                    if i < 180:
                        progress = (region.means(rgb @ WEIGHTS) - dark["linear"])[
                            mask
                        ] / delta[mask]
                        first_three.append(progress if phase == "on" else 1 - progress)
                    if i >= 540:
                        tail.append(region.means(display(rgb) @ WEIGHTS)[mask])
                if clip:
                    if view == "gallery":
                        pixels = display(rgb)
                    else:
                        shaded = frame(index, 10 | int(phase != "on"), q)[2]
                        linear = shaded[:, :, :3].astype("f4") / 16
                        pixels = display(linear)
                        if shaded_endpoints is not None and i == count - 1:
                            shaded_endpoints[phase] = linear @ WEIGHTS, pixels @ WEIGHTS
                    for packet in stream.encode(
                        av.VideoFrame.from_ndarray(pixels, format="rgb24")
                    ):
                        video.mux(packet)
                if i == 179 and phase == "on":
                    endpoints["first_on_180"] = ray_hash.hexdigest()
            endpoints[phase] = ray_hash.hexdigest()
            if first_three:
                report[phase] = response(first_three)
    if video:
        for packet in stream.encode():
            video.mux(packet)
    if tail:
        swing = np.ptp(tail, axis=0)
        report["steady"] = dict(
            within_two=int((swing <= 2).sum()),
            zero=int((swing == 0).sum()),
            p95=float(np.percentile(swing, 95)),
        )
    if wake_alpha:
        for label, samples in (("wake", wake_alpha), ("next_update", next_alpha)):
            data = np.concatenate(samples)
            report[label] = dict(
                n=data.size,
                p50=float(np.median(data)) if data.size else None,
                p95=float(np.percentile(data, 95)) if data.size else None,
                above_09=int((data >= 0.9).sum()),
            )
    return report, endpoints


def steady_accuracy(cache, region, refs, labels):
    dark, lit = refs
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3)
    mask &= abs(lit["linear"] - dark["linear"]) > 1e-8
    result = {}
    for name in labels:
        tail = []
        with av.open(str(cache / f"gallery-{name}.mkv")) as video:
            for i, frame in enumerate(video.decode(video=0)):
                if i == 240:
                    break
                if i >= 180:
                    pixels = frame.to_ndarray(format="rgb24")
                    tail.append(region.means(pixels @ WEIGHTS)[mask])
        if len(tail) != 60:
            raise ValueError("missing final second in lossless review")
        stable = np.ptp(tail, axis=0) <= 2
        error = abs(np.mean(tail, axis=0) - lit["display"][mask])
        result[name] = dict(
            blocks=error.size,
            accurate=int((error <= 2).sum()),
            stable_and_accurate=int((stable & (error <= 2)).sum()),
            stable_but_inaccurate=int((stable & (error > 2)).sum()),
            error_p95=float(np.percentile(error, 95)),
        )
    return result


def compare_movie(cache, view, output, labels):
    def frames():
        with ExitStack() as stack:
            readers = [
                stack.enter_context(av.open(str(cache / f"{view}-{name}.mkv")))
                for name in labels
            ]
            for i, pair in enumerate(
                zip(*(r.decode(video=0) for r in readers), strict=True)
            ):
                phase = "ON" if i < 240 else "OFF"
                elapsed = (i + 1 if i < 180 else i + 361 if i < 240 else i - 239) / 60
                w, h = SHAPE[::-1]
                board = Image.new("RGB", (2 * w, h + 26))
                draw = ImageDraw.Draw(board)
                for col, (pic, name) in enumerate(zip(pair, labels)):
                    kind = "indirect" if view == "gallery" else "shaded"
                    draw.text(
                        (col * w + 6, 6),
                        f"{view} {kind} | {name} | Sun {phase} {elapsed:.2f} s",
                    )
                    board.paste(pic.to_image(), (col * w, 26))
                yield board

    encode(output, frames(), 420)


def prepare_checkpoint(source, init, ratio, *, stride=5):
    shutil.copytree(source, init)
    if ratio:
        old = stats(source)
        with (init / "state-3").open("r+b") as f:
            f.truncate(PREFIX + gpu.PROBES * 36 * stride * 16)
        state = stats(init, "r+", stride=stride)
        state[:, :, 5:] = 0
        state[:, :, :3] = old[:, :, :3]
        state[:, :, 1:3, 3] = 0
        state[:, :, 4, :3] = old[:, :, 1, :3]
        state[:, :, 4, 3] = 0
        del old
    else:
        state = stats(init, "r+")
    state[:, :, 3] = 0
    state.flush()
    del state


def courtyard_fixture(cache):
    courtyard = cache / "courtyard"
    courtyard.mkdir()
    for p in ("tri.bin", "world.bin"):
        (courtyard / p).hardlink_to(DEFAULT_FIXTURE / p)
    shutil.copytree(DEFAULT_FIXTURE / "scene", courtyard / "scene", copy_function=shutil.copyfile)
    scene = courtyard / "scene/scene.json"
    config = json.loads(scene.read_bytes())
    views = config["settings"]["views"]
    views["gallery"] = views["renderer"]
    write_json(scene, config)
    return courtyard


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sun", type=Path)
    parser.add_argument("directional", type=Path, help="published directional MSME run")
    parser.add_argument(
        "--ratio", action="store_true", help="compare the signal/variance gain with EA"
    )
    args = parser.parse_args()
    sun, baseline = args.sun.resolve(), args.directional.resolve()
    manifest = json.loads((baseline / "inputs.json").read_bytes())
    base_exe = baseline.parent / "capture.exe"
    label = "Ratio" if args.ratio else "Hold"
    labels = ("EA", label)
    folder = gpu.BASE.with_name("ea-" + label.lower())
    candidate = folder / "capture.exe"
    if (
        digest(base_exe) != manifest["exe"]
        or fixture_digest(DEFAULT_FIXTURE) != manifest["fixture"]
    ):
        raise ValueError("unmatched control")
    refs = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    results = dict(
        seed=manifest["seed"], baseline=digest(base_exe), candidate=digest(candidate)
    )
    with TemporaryDirectory(dir=folder) as temp:
        cache = Path(temp)
        init = cache / "initial"
        prepare_checkpoint(baseline / "sun-dark", init, args.ratio)
        courtyard = courtyard_fixture(cache)
        matched = None
        for view, warm in (("gallery", 0), ("gallery", 600), ("courtyard", 600)):
            gpu.DEFAULT_FIXTURE = DEFAULT_FIXTURE if view == "gallery" else courtyard
            key = f"{view}_{warm}"
            results[key] = {}
            pairs = []
            for name, exe in zip(labels, (base_exe, candidate)):
                with ExitStack() as stack:
                    report, hashes = capture(
                        exe,
                        baseline / "sun-dark" if name == "EA" else init,
                        refs,
                        region,
                        view,
                        warm,
                        name,
                        manifest["seed"],
                        cache,
                        stack,
                    )
                pairs.append(hashes)
                results[key][name.lower()] = report
                print(key, name, report.get("steady", report.get("on")), flush=True)
            if pairs[0] != pairs[1] or (
                matched and matched != pairs[0]["first_on_180"]
            ):
                raise ValueError("unmatched lighting observations")
            matched = pairs[0]["first_on_180"]
            results[key]["ray_count_hashes"] = pairs[0]
            if warm:
                compare_movie(
                    cache, view, folder / f"{view}-{label.lower()}.mp4", labels
                )
                if view == "gallery":
                    write_json(
                        folder / "gallery-steady.json",
                        steady_accuracy(cache, region, refs, labels),
                    )
        write_json(folder / "response.json", results)


if __name__ == "__main__":
    main()
