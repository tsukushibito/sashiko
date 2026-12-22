"""Verify registered views and publish a portable comparison of unmodified PNG shots."""
import argparse
import csv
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


def groups(root):
    source = json.loads((root / "groups.json").read_bytes())
    grid = source["recipe"]["grid"]
    if grid["tiles"] != [4, 4] or grid["tile_cells"] * grid["spacing_mm"] != 64000:
        raise ValueError("group review requires the 256 m pilot")
    roads = []
    for layer in source["layers"]:
        for stroke in layer["strokes"]:
            kind = stroke["effect"]["kind"]
            if layer["enabled"] and kind in ("river", "road"):
                roads.append(dict(kind=kind, points=stroke["area"]["points"],
                                  radius=stroke["area"]["radius"]))
    # IDs are 64-bit. Preserve them as strings across the JSON/JS boundary.
    with (root / "groups.csv").open(encoding="utf8", newline="") as f:
        rocks = [{k: v if k in ("id", "parent", "kind") else float(v)
                  for k, v in row.items()} for row in csv.DictReader(f)]
    ids = {p["id"] for p in rocks}
    if (not rocks or len(ids) != len(rocks)
            or any(p["parent"] != "0" and p["parent"] not in ids for p in rocks)):
        raise ValueError("unresolved rock group")
    data = dict(rocks=rocks, paths=roads, span=256,
                origin=[v * grid["spacing_mm"] / 1000 for v in grid["origin"]],
                pins=[str(p["id"]) for p in source["bedrock"]["rocks"]["pins"]])
    page = Path(__file__).with_name("group_review.html").read_text(encoding="utf8")
    return page.replace("/*PLACEMENTS*/", json.dumps(data, allow_nan=False).replace("<", "\\u003c"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("variants", nargs="+", help="key=label for key-view-weather folders")
    parser.add_argument("--ravine", action="store_true", help="require all four views and skies in each group")
    parser.add_argument("--groups", action="store_true", help="include the group ownership map")
    args = parser.parse_args()
    views, copies = collect(args.input, args.variants)
    if args.ravine:
        require_ravine(views, len(args.variants))
    for source, rel in copies:
        dest = args.output / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
    page = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
    if args.groups:
        (args.output / "groups.html").write_text(groups(args.input), encoding="utf8")
        page = page.replace("<!--SECTIONS-->", '<a href="groups.html">岩の配置と接地を見る ↗</a>')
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
