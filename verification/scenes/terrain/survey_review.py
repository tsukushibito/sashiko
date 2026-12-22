"""Verify registered views and publish a portable comparison of unmodified PNG shots."""
import argparse
import json
from pathlib import Path
import re
import shutil
import struct

PARAMS = ("camera", "display_hz", "extent", "scene", "shadows", "ssr",
          "warmup", "auto_exposure", "compensation_ev", "water_view")
FRAME = ("n", "tick", "sun", "direct_lux", "sky_lux", "light_dir", "eye", "yaw", "pitch", "rain", "ev")


def shot(folder):
    with (folder / "survey.ndjson").open(encoding="utf8") as f:
        header = json.loads(next(f))
        last = None
        for n, line in enumerate(f, 1):
            last = json.loads(line)
            if last["n"] != n:
                raise ValueError(f"{folder}: missing frame {n}")
        if last is None:
            raise ValueError(f"{folder}: no survey")
    pose = {k: header[k] for k in PARAMS} | {k: last[k] for k in FRAME}
    image = folder / f"{last['n']:03}.png"
    with image.open("rb") as f:
        sig, length, chunk, width, height = struct.unpack(">8sI4sII", f.read(24))
    if (sig != b"\x89PNG\r\n\x1a\n" or length != 13 or chunk != b"IHDR"
            or [width, height] != header["extent"]):
        raise ValueError(f"{folder}: invalid PNG or wrong extent")
    return pose, image


def collect(root, items):
    views = {}
    copies = []
    seen = set()
    for item in items:
        key, title = item.split("=", 1)
        if not re.fullmatch("[a-z0-9_]+", key) or key in seen:
            raise ValueError(f"bad group {key}")
        seen.add(key)
        found = False
        for file in sorted(root.glob(f"{key}-*/survey.ndjson")):
            folder = file.parent
            view, season = folder.name[len(key) + 1:].rsplit("-", 1)
            if season == "pass":
                continue
            pose, image = shot(folder)
            name = f"{view}-{season}"
            row = views.setdefault(name, dict(view=view, weather=season, pose=pose, images=[]))
            if row["pose"] != pose:
                raise ValueError(f"{folder}: camera, time, weather, exposure or settings changed")
            rel = f"{key}/{name}.png"
            row["images"].append(dict(src=rel, label=title))
            copies.append((image, rel))
            found = True
        if not found:
            raise ValueError(f"{key}: no still surveys")
    return list(views.values()), copies


def require_ravine(views, count):
    complete = {(row["view"], row["weather"]) for row in views if len(row["images"]) == count}
    for view in ("valley", "east-wall", "west-spur", "road-cut"):
        for sky in ("noon", "dusk", "cloud", "rain"):
            if (view, sky) not in complete:
                raise ValueError(f"missing comparison at {view} in {sky}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("variants", nargs="+", help="key=label for key-view-weather folders")
    parser.add_argument("--ravine", action="store_true", help="require all four views and skies in each group")
    args = parser.parse_args()
    views, copies = collect(args.input, args.variants)
    if args.ravine:
        require_ravine(views, len(args.variants))
    for source, rel in copies:
        dest = args.output / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
    page = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
    if (args.output / "sections.html").is_file():
        page = page.replace("<!--SECTIONS-->", '<a href="sections.html">地形の断面を見る ↗</a>')
        page = page.replace("岩の形と質感を比べる", "林道と岩肌を比べる")
    if (args.output / "before-after.mp4").is_file():
        page = page.replace("<!--MOVIE-->", '<a href="before-after.mp4">左右比較の動画を開く ↗</a>')
    data = json.dumps(views, ensure_ascii=False, allow_nan=False).replace("<", "\\u003c")
    (args.output / "index.html").write_text(page.replace("/*SHOTS*/", data), encoding="utf8")
    print(f"{len(copies)} images in {len(views)} registered views")


if __name__ == "__main__":
    main()
