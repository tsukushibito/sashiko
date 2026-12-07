"""Recompute static and moving Sponza comparisons from the two evidence archives."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import zipfile

import numpy as np

from build import ARCHIVE, PASSES, ROOT

EVIDENCE = ROOT / "docs/verification/lighting/ddgi/sponza-paper-adgi-evidence.zip"
VIEWS = ("gallery", "renderer")
SEEDS = (73, 91, 113)


def load_csv(archive, name):
    return np.loadtxt(io.BytesIO(archive.read(name)), delimiter=",", skiprows=1)


def pack(folder, target):
    with zipfile.ZipFile(
        target, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=7
    ) as z:
        def digest(file):
            return hashlib.sha256(file.read_bytes()).hexdigest()

        shaders = [name + ".spv" for name, _, _ in PASSES] + ["prepare.spv"]
        shader_dir = Path("source/shaders/ddgi")
        fingerprints = {s: digest(folder / shader_dir / s) for s in shaders}
        provenance = {"spirv_sha256": fingerprints, "baseline_zip_sha256": digest(ARCHIVE)}
        replay = folder / "replay"
        if (replay / shader_dir).exists():
            assert all(digest(replay / shader_dir / s) == h for s, h in fingerprints.items())
            case = Path("gallery-73-static-32-validation")
            files = ("work.csv", "mean.bin", "series.csv")
            assert all(digest(folder / case / f) == digest(replay / case / f) for f in files)
            provenance["matched_replay_sha256"] = {f: digest(replay / case / f) for f in files}
            z.write(replay / case / "run.log", "replay-validation.log")
        z.writestr("provenance.json", json.dumps(provenance, indent=2))
        for case in sorted(folder.iterdir()):
            if not (case / "done").exists():
                continue
            for name in ("run.log", "series.csv", "work.csv", "timing.csv"):
                z.write(case / name, case.name + "/" + name)
            if (case / "mean.bin").exists():
                raw = (
                    np.fromfile(case / "mean.bin", "<f4")
                    .reshape(111, 4, 144, 4, 3)
                    .mean((1, 3))
                )
                data = io.BytesIO()
                np.save(data, raw, allow_pickle=False)
                z.writestr(case.name + "/mean.npy", data.getvalue())


def static(series, image, ref, mask, region, frames=4096):
    rows = series[series[:, 1] == region]
    assert np.array_equal(rows[:, 0], np.arange(frames - 511, frames + 1))
    use = ((mask.reshape(111, 4, 144, 4) & (1 << region)) != 0).all((1, 3))
    return dict(
        adjacent=float(rows[1:, 4].mean()),
        drift=float(abs(rows[256:, 3].mean() - rows[:256, 3].mean())),
        error=float(
            np.linalg.norm((image - ref)[use], axis=1).mean()
            / np.linalg.norm(ref[use], axis=1).mean()
        ),
    )


def motion(sham, plate):
    a, b = [s[s[:, 1] == 2] for s in (sham, plate)]
    f = a[:, 0]
    assert np.array_equal(f, b[:, 0]) and np.array_equal(f, np.arange(768, 1825, 4))
    assert np.array_equal(sham[sham[:, 0] == 768], plate[plate[:, 0] == 768])
    delta = a[:, 2] - b[:, 2]
    amp = delta[(f >= 1168) & (f <= 1296)].mean()
    assert amp > 0
    avg = np.convolve(delta, np.ones(4) / 4, "valid") / amp
    def recovered(fraction):
        stays = np.logical_and.accumulate((np.abs(avg) <= fraction)[::-1])[::-1]
        hits = f[3:][(f[3:] > 1296) & stays]
        return int(hits[0] - 1296) if len(hits) else None
    return dict(
        plateau=float(amp),
        half_recovery=recovered(0.5),
        recovery=recovered(0.1),
        tail_fraction=float(delta[-8:].mean() / amp),
    )


def check_work(w, frames, static_scene):
    assert w.shape == (frames, 5) and np.array_equal(w[:, 0], np.arange(1, frames + 1))
    # Initially a chain can start inside an excluded probe before finding positive support.
    assert np.all(w[:, 1] == 88296) and np.all((w[:, 2] > 0) & (w[:, 2] <= 65536))
    assert np.all(w[-512:, 2] == 65536)
    if static_scene:
        assert np.all(w[:, 3:] == 0)


def evaluate(path):
    report = dict(static={}, extended_gallery={}, motion={}, timing_ms={})
    with zipfile.ZipFile(ARCHIVE) as old, zipfile.ZipFile(path) as new, np.load(
        io.BytesIO(old.read("images.npz"))
    ) as images:
        provenance = json.loads(new.read("provenance.json"))
        assert hashlib.sha256(ARCHIVE.read_bytes()).hexdigest() == provenance["baseline_zip_sha256"]
        for seed in SEEDS:
            for view in VIEWS:
                name = f"{view}-{seed}"
                case = name + "-static-4096/"
                bench = f"round-0-{name}-static-2992-4096"
                raw = np.load(
                    io.BytesIO(new.read(case + "mean.npy")), allow_pickle=False
                )
                ref, mask = images[view + "-ref"], images[view + "-mask"]
                work = load_csv(new, case + "work.csv")
                check_work(work, 4096, True)
                report["static"][name] = {}
                for r in range(2 if view == "gallery" else 1):
                    report["static"][name][("screen", "ceiling")[r]] = {
                        "round": static(
                            load_csv(old, "runs/" + bench + "/series.csv"),
                            images[bench],
                            ref,
                            mask,
                            r,
                        ),
                        "paper": static(
                            load_csv(new, case + "series.csv"), raw, ref, mask, r
                        ),
                    }
            extended = f"gallery-{seed}-static-8192/"
            longer = load_csv(new, extended + "series.csv")
            raw = np.load(io.BytesIO(new.read(extended + "mean.npy")), allow_pickle=False)
            w = load_csv(new, extended + "work.csv")
            check_work(w, 8192, True)
            report["extended_gallery"][str(seed)] = {
                name: static(longer, raw, images["gallery-ref"], images["gallery-mask"], r, 8192)
                for r, name in enumerate(("screen", "ceiling"))
            }
            pair = {}
            for arm in ("paper", "round"):
                series = []
                for sc in ("silentsham", "silentplate"):
                    base = f"gallery-{seed}-{sc}"
                    z, case = (
                        (new, base + "-1824/")
                        if arm == "paper"
                        else (old, "runs/round-0-" + base + "-2992-1824/")
                    )
                    series.append(load_csv(z, case + "series.csv"))
                    if arm == "paper":
                        w = load_csv(z, case + "work.csv")
                        check_work(w, 1824, sc == "silentsham")
                        active = w[w[:, 3] > 0, 0]
                        assert np.all(w[:, 3] % 8 == 0) and np.all(
                            w[:, 3] <= 64 * 11037
                        )
                        if sc == "silentsham":
                            assert not len(active) and np.all(w[:, 4] == 0)
                        else:
                            assert (
                                len(active)
                                and min(active) >= 769
                                and np.any(active >= 1297)
                            )
                            pair["first_dynamic_frame"] = int(min(active))
                            pair["last_dynamic_frame"] = int(max(active))
                            pair["peak_dynamic_rays"] = int(w[:, 3].max())
                pair[arm] = motion(*series)
            report["motion"][str(seed)] = pair
        for arm in ("paper", "round"):
            cases = (
                ["gallery-73-perf-768"]
                if arm == "paper"
                else [f"runs/round-0-gallery-73-perf-2992-1024-r{i}" for i in range(5)]
            )
            percentiles = []
            for case in cases:
                buf = io.BytesIO(
                    (new if arm == "paper" else old).read(case + "/timing.csv")
                )
                t = np.loadtxt(buf, delimiter=",", skiprows=1, usecols=(0, 2))
                t = t[(t[:, 0] >= 129) & (t[:, 0] <= 768), 1]
                assert len(t) == 640 and np.all(t > 0)
                percentiles.append(np.percentile(t, [50, 95]))
            report["timing_ms"][arm] = np.median(percentiles, axis=0).tolist()
    return report


def figure(path, target):
    from PIL import Image, ImageDraw, ImageFont

    canvas = Image.new("RGB", (1200, 392), "white")
    draw = ImageDraw.Draw(canvas)
    font = ImageFont.load_default(size=17)
    heading = ImageFont.load_default(size=24)
    palette = ("#526473", "#00796D")
    draw.text((25, 12), "Shadow remaining after the occluder leaves", font=heading, fill="#172932")
    draw.text((25, 49), "Plate/sham luminance difference as a fraction of each run's occluded plateau", font=font, fill="#344752")
    with zipfile.ZipFile(ARCHIVE) as old, zipfile.ZipFile(path) as new:
        for col, seed in enumerate(SEEDS):
            left, right = 51+col*392, 377+col*392
            top, bottom = 116, 300
            def x(fr):
                return left + (fr+32)/560*(right-left)
            def y(val):
                return bottom - (val+.15)/1.5*(bottom-top)
            draw.text((left, 86), f"Seed {seed}", font=font, fill="#172932")
            draw.rectangle((left, y(.1), right, y(-.1)), fill="#DFEEEB")
            draw.rectangle((x(0), top, x(16), bottom), fill="#F4EADD")
            for val in (0., .5, 1.):
                draw.line((left, y(val), right, y(val)), fill="#CDD3D5")
                draw.text((left-6, y(val)), f"{val:.1f}", anchor="rm", font=font, fill="#42525B")
            for fr in (0, 200, 400, 528):
                draw.text((x(fr), bottom+8), str(fr), anchor="mt", font=font, fill="#42525B")
            for z,color in zip((old,new),palette):
                pair = []
                for sc in ("silentsham", "silentplate"):
                    name = f"gallery-{seed}-{sc}"
                    folder = name + "-1824" if z is new else "runs/round-0-" + name + "-2992-1824"
                    s = load_csv(z, folder + "/series.csv")
                    pair.append(s[s[:, 1] == 2])
                f = pair[0][:, 0]
                diff = pair[0][:, 2] - pair[1][:, 2]
                plateau = diff[(f >= 1168) & (f <= 1296)].mean()
                values = np.convolve(diff, np.ones(4)/4, "valid")/plateau
                points = [(x(fr), y(val)) for fr,val in zip(f[3:]-1296,values) if fr >= -32]
                draw.line(points, fill=color, width=3)
    draw.text((475, 339), "Frames from start of exit", font=font, fill="#172932")
    for left, color, label in zip((242, 459), palette, ("Cyclic, 256 rays", "ADGI trial")):
        draw.line((left, 375, left+34, 375), fill=color, width=4)
        draw.text((left+43, 375), label, anchor="lm", font=font, fill="#172932")
    draw.rectangle((636, 367, 668, 383), fill="#DFEEEB")
    draw.text((679, 375), "Within 10% of plateau", anchor="lm", font=font, fill="#172932")
    canvas.save(target)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--evidence", type=Path, default=EVIDENCE)
    p.add_argument("--figure", type=Path, help="save the paired plate-exit curves")
    p.add_argument(
        "--pack",
        type=Path,
        metavar="CAPTURE_DIR",
        help="package the completed captures before evaluating",
    )
    a = p.parse_args()
    if a.pack:
        pack(a.pack, a.evidence)
    print(json.dumps(evaluate(a.evidence), indent=2, allow_nan=False))
    if a.figure:
        figure(a.evidence, a.figure)
