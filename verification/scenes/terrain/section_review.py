"""Align three 'sections' runs before drawing the graded road profiles."""
import argparse
import csv
import json
import math
from pathlib import Path

SECTIONS = ("road", "end", "east", "west", "ford")
FIELDS = ("x", "z", "detail_m", "step_m", "angle_deg", "soil_m")


def load(root):
    data = {key: {} for key in SECTIONS}
    for name in ("base", "graded", "rocky"):
        with (root / (name + ".csv")).open(encoding="utf-8-sig", newline="") as stream:
            for line in csv.DictReader(stream):
                profile = data[line["section"]].setdefault(name, [])
                row = {k: float(line[k]) for k in FIELDS}
                if not all(math.isfinite(v) for v in row.values()):
                    raise ValueError(f"invalid {name} cross-section")
                profile.append(row)
        for key, runs in data.items():
            rows = runs.get(name, [])
            points = [(p["x"], p["z"]) for p in rows]
            if len(rows) < 2 or any(math.dist(a, b) != 0.5 for a, b in zip(points, points[1:])):
                raise ValueError(f"{key} must be sampled every 50 cm")
            if points != [(p["x"], p["z"]) for p in runs["base"]]:
                raise ValueError(f"misregistered {name} profile {key}")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing base, graded and rocky CSV files")
    args = parser.parse_args()
    root = args.directory
    data = json.dumps(load(root), allow_nan=False, separators=(",", ":"))
    html = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
    if (root / "index.html").is_file():
        html = html.replace("<!--SURVEY-->", '<a href="index.html">描画の比較を見る ↗</a>')
    (root / "sections.html").write_text(html.replace("/*DATA*/", data), encoding="utf8")


if __name__ == "__main__":
    main()
