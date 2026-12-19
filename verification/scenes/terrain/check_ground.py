"""Check registered 1080p ground surveys, optionally against an earlier run."""
import argparse
import json
from pathlib import Path

from PIL import Image
import numpy as np

from check import difference, require


FRAMES = (1, 17, 32, 48, 65, 96, 120, 168, 210, 241)
TERRAIN = [f"tile-{i:02}" for i in range(6)] + ["river"]
PARTS = TERRAIN + ["pools"]
CONTROL_PARTS = TERRAIN + ["pool-0", "pool-1"]
KEYS = ("n", "eye", "yaw", "pitch", "clock", "sun", "ev", "rain")


def survey(root, *, control=False, channel="Shaded", ssr=True):
    header, *rows = map(json.loads, (root / "survey.ndjson").read_text(encoding="utf8").splitlines())
    require(header["extent"] == [1920, 1080] and header["warmup"] == 48 and header["ssr"] is ssr,
            f"{root}: unexpected survey settings")
    objects = header["objects"]
    valid = objects == PARTS or control and objects == CONTROL_PARTS
    require(valid and header["prop_groups"] == 0,
            f"{root}: missing water or residual props")
    if not control:
        require(header["water_view"] == channel, f"{root}: unexpected water diagnostics")
        require(all(abs(r["residual"]) < 1e-6 and 0 <= r["turbidity"] <= 1
                    and r["trail_depth"] >= 0 for r in rows), f"{root}: water state")
    require(len(rows) in (1, 241) and all(r["n"] == i for i, r in enumerate(rows, 1)),
            f"{root}: incomplete trajectory")
    require((root / "audio.f32").stat().st_size == len(rows) * 800 * 2 * 4, f"{root}: audio duration")
    if max(r["rain"] for r in rows) > 0:
        require(len(rows) == 241, f"{root}: short storm")
        require([rows[n-1]["rain"] for n in (1, 120, 168, 241)] == [0, 90, 0, 0],
                f"{root}: storm timing")
        require(rows[0]["pool"] == 0 and 0 < rows[-1]["pool"] < rows[167]["pool"],
                f"{root}: missing fill or recession")
    else:
        require(all(r["pool"] == 0 for r in rows), f"{root}: unexpected standing water")
    if not control:
        count = rows[-1]["foot_impacts"]
        if header["camera"] in ("Ford", "Wade") and len(rows) == 241:
            require(count > 0 and rows[-1]["foot_sprays"] >= count,
                    f"{root}: no wet footfalls")
            require(all(0 <= b["foot_impacts"] - a["foot_impacts"] <= 1
                        for a, b in zip(rows, rows[1:])), f"{root}: repeated footfall")
        else:
            require(count == rows[-1]["foot_sprays"] == 0, f"{root}: phantom footsteps")
        if max(r["rain"] for r in rows) == 0:
            require(rows[-1]["rain_impacts"] == 0, f"{root}: dry raindrop")
    frames = sorted(int(f.stem) for f in root.glob("*.png"))
    expected = ([1],) if len(rows) == 1 else (list(FRAMES), list(range(1, 242)))
    require(frames in expected, f"{root}: missing PNGs")
    for n in frames:
        with Image.open(root / f"{n:03}.png") as im:
            require(im.size == (1920, 1080) and im.mode == "RGB", f"{root}: frame {n}")
            im.verify()
    return header, rows


def compare(root, before):
    data, rows = survey(root)
    require(data.get("shadows") == "Vsm", f"{root}: use VSM for the ground survey")
    stats = {}
    if before:
        ref, prior = survey(before, control=True)
        require(len(prior) == len(rows), f"{root}: changed duration")
        for key in ("camera", "extent", "scene", "warmup", "ssr", "shadows"):
            require(data[key] == ref[key], f"{root}: changed {key}")
        for a, b in zip(rows, prior):
            require(all(a[k] == b[k] for k in KEYS), f"{root}: comparison changed camera, EV or weather at {a['n']}")
        require((root / "audio.f32").read_bytes() == (before / "audio.f32").read_bytes(),
                f"{root}: audio timeline mismatch")
    for n in ([1] if len(rows) == 1 else [1, 120, 168, 241]):
        with Image.open(root / f"{n:03}.png") as im:
            frame = np.asarray(im, dtype=np.float32)
        require(frame.std() > 2, f"{root}: empty frame {n}")
        if before:
            with Image.open(before / f"{n:03}.png") as im:
                delta = difference(frame, np.asarray(im, dtype=np.float32))
            # A dry road without visible water can match almost exactly.
            # Record both storage models without requiring the old volumes.
            stats[n] = dict(rgb_mae=round(float(delta), 3),
                            before_m3=round(prior[n-1]["pool"], 6),
                            after_m3=round(rows[n-1]["pool"], 6))
    if stats and len(rows) == 241:
        require(max(s["rgb_mae"] for s in stats.values()) > 1, f"{root}: identical survey")
    print(root.name, data["scene"], data["camera"], len(rows), "frames OK", stats)


def check_shadows(folder):
    """Use a sunlit rut, a second sunlit patch and a real wall shadow.

    The comparison is between stills taken with the same bed, lens, material,
    weather, GI and exposure. Count display luma code values, not physical lux.
    """
    for camera, minute in (("Shoulder", 532), ("Road", 585), ("Shoulder", 508)):
        name = f"{camera.lower()}-{minute}"
        settings = None
        images = {}
        for kind in ("Vsm", "Off"):
            root = folder / f"{name}-{kind.lower()}"
            header, row = map(json.loads, (root / "survey.ndjson").read_text(encoding="utf8").splitlines())
            require(header.pop("shadows") == kind and header["camera"] == camera
                    and header["extent"] == [1920, 1080] and header["warmup"] == 48
                    and header["objects"] == PARTS and header["prop_groups"] == 0
                    and header["scene"] == "terrain-rain-gi" and header["ssr"],
                    f"{root}: wrong shadow setup")
            require(row["sun"] == minute * 60 * 60000 and row["rain"] == 0 and row["n"] == 1,
                    f"{root}: wrong light or weather")
            if settings is None:
                settings = header, row
            require(settings == (header, row), f"{root}: unregistered shadow comparison")
            with Image.open(root / "001.png") as im:
                require(im.size == (1920, 1080) and im.mode == "RGB", f"{root}: frame size")
                images[kind] = np.asarray(im.convert("L"), dtype=np.int16)
        dark = int(np.count_nonzero(images["Off"] - images["Vsm"] >= 10))
        print(name, "pixels darker by at least 10/255", dark)
        if minute == 508:
            require(dark > 0.85 * images["Vsm"].size
                    and dark < 0.99 * images["Vsm"].size,
                    f"{name}: missing or displaced valley wall shadow")
        else:
            require(dark < images["Vsm"].size * 0.0005,
                    f"{name}: excessive terrain self-shadow")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="*", type=Path)
    parser.add_argument("--shadows", type=Path, help="Directory of matched shadow stills")
    parser.add_argument("--before", type=Path, help="Parent of matching baseline survey folders")
    args = parser.parse_args()
    if args.shadows:
        check_shadows(args.shadows)
    elif not args.runs:
        parser.error("specify survey folders or --shadows")
    for root in args.runs:
        compare(root, args.before / root.name if args.before else None)


if __name__ == "__main__":
    main()
