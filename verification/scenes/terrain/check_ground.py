"""Check registered 1080p ground surveys, optionally against an earlier run."""
import argparse
import json
from pathlib import Path

from PIL import Image
import numpy as np

from check import difference, require


FRAMES = (1, 17, 32, 48, 65, 96, 120, 168, 210, 241)
PARTS = [f"tile-{i:02}" for i in range(6)] + ["river", "pool-0", "pool-1"]
KEYS = ("n", "eye", "yaw", "pitch", "clock", "sun", "ev", "rain", "pool")


def survey(root):
    header, *rows = map(json.loads, (root / "survey.ndjson").read_text(encoding="utf8").splitlines())
    require(header["extent"] == [1920, 1080] and header["warmup"] == 48 and header["ssr"],
            f"{root}: unexpected survey settings")
    require(header["objects"] == PARTS and header["prop_groups"] == 0,
            f"{root}: missing water or residual props")
    require(len(rows) == 241 and all(r["n"] == i for i, r in enumerate(rows, 1)),
            f"{root}: incomplete trajectory")
    require((root / "audio.f32").stat().st_size == 241 * 800 * 2 * 4, f"{root}: audio duration")
    if max(r["rain"] for r in rows) > 0:
        require([rows[n-1]["rain"] for n in (1, 120, 168, 241)] == [0, 90, 0, 0],
                f"{root}: storm timing")
        require(rows[0]["pool"] == 0 and 0 < rows[-1]["pool"] < rows[167]["pool"],
                f"{root}: missing fill or recession")
    else:
        require(all(r["pool"] == 0 for r in rows), f"{root}: unexpected standing water")
    frames = sorted(int(f.stem) for f in root.glob("*.png"))
    require(frames in (list(FRAMES), list(range(1, 242))), f"{root}: missing PNGs")
    for n in frames:
        with Image.open(root / f"{n:03}.png") as im:
            require(im.size == (1920, 1080) and im.mode == "RGB", f"{root}: frame {n}")
            im.verify()
    return header, [{key: r[key] for key in KEYS} for r in rows]


def compare(root, before):
    data, rows = survey(root)
    require(data.get("shadows") == "Vsm", f"{root}: use VSM for the ground survey")
    stats = {}
    if before:
        ref, prior = survey(before)
        for key in ("camera", "extent", "scene", "warmup", "ssr"):
            require(data[key] == ref[key], f"{root}: changed {key}")
        for a, b in zip(rows, prior):
            require(a == b, f"{root}: comparison changed camera, EV or weather at {a['n']}")
        require((root / "audio.f32").read_bytes() == (before / "audio.f32").read_bytes(),
                f"{root}: audio timeline mismatch")
    for n in (1, 120, 168, 241):
        with Image.open(root / f"{n:03}.png") as im:
            frame = np.asarray(im, dtype=np.float32)
        require(frame.std() > 2, f"{root}: empty frame {n}")
        if before:
            with Image.open(before / f"{n:03}.png") as im:
                delta = difference(frame, np.asarray(im, dtype=np.float32))
            require(delta > 1, f"{root}: identical ground at frame {n}")
            stats[n] = round(delta, 2)
    print(root.name, data["scene"], data["camera"], "241 frames OK", stats)


def check_shadows(folder):
    """Use a sunlit rut, a second sunlit patch and a real wall shadow.

    The comparison is between stills taken with the same bed, lens, material,
    weather, GI and exposure. Count display luma code values, not physical lux.
    """
    for camera, minute in (("Shoulder", 532), ("Road", 585), ("Shoulder", 508)):
        name = f"{camera.lower()}-{minute}"
        settings = None
        images = {}
        for kind in ("Csm", "Vsm", "Off"):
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
        dark = {k: int(np.count_nonzero(images["Off"] - images[k] >= 10)) for k in ("Csm", "Vsm")}
        print(name, "pixels darker by at least 10/255", dark)
        if minute == 508:
            require(dark["Vsm"] > 0.85 * images["Vsm"].size
                    and abs(dark["Vsm"] - dark["Csm"]) < 0.02 * images["Vsm"].size,
                    f"{name}: missing or displaced valley wall shadow")
        else:
            require(dark["Vsm"] < images["Vsm"].size * 0.0005,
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
