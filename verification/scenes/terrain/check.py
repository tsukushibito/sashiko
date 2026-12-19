"""Cross-check committed QA observations and images for one renderer API."""
import argparse
import json
from pathlib import Path
import numpy as np
from PIL import Image


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def require(test, reason):
    if not test:
        raise ValueError(reason)


def frame(root, n):
    return read(root / "frames" / f"{n:06}.json")["info"]


def image(root, n):
    with Image.open(root / "frames" / f"{n:06}.png") as im:
        return np.asarray(im.convert("RGB"), dtype=np.float32)


def difference(a, b):
    require(a.shape == b.shape, "image size mismatch")
    return float(np.mean(np.abs(a - b)))


def check(root, job):
    name = job["scenario"]["route"]
    summary = read(root / "summary.json")
    wet = name in ("terrain-water", "terrain-rain", "terrain-rain-gi")
    total = 241 if wet else 65
    require(summary["verdict"] == "PASS" and summary["checked"] == total
            and not summary["missing"], f"{root.name} {summary}")
    with (root / "samples.ndjson").open(encoding="utf-8") as file:
        rows = {n: json.loads(line)["info"] for n, line in enumerate(file, 1)}
    require(len(rows) == total and all(row["frame"] == n for n, row in rows.items()),
            f"{name}: missing or reordered observations")
    for n in summary["saved"]:
        require(rows[n] == frame(root, n), f"{name} {n}: retained frame differs from sample")
    samples = {n: row["state"] for n, row in rows.items()}
    for n, s in samples.items():
        require(s["route"] == name and s["tiles"] == 16, f"{name} {n}: wrong terrain")
        require(not s["faults"] and not s["rejected"] and s["rms"] > 0,
                f"{name} {n}: effect capacity or silent audio block")
        require(abs(s["residual"]) < 1e-6, f"{name} {n}: water mass")
        require(s["ddgi"] == s["wet_gi"] == (name == "terrain-rain-gi"),
                f"{name} {n}: indirect variant")
        require(rows[n]["exposure"] > 0, f"{name} {n}: exposure")
    result = {"session": job["session"], "checked": total}
    if name == "terrain-generation":
        require(samples[1]["erosion_m3"] > 0 and rows[1]["eye"] != rows[65]["eye"],
                "missing aerial survey")
    elif name == "terrain-erosion":
        require(samples[17]["erosion_m3"] == 0 < samples[32]["erosion_m3"],
                "erosion did not switch")
    elif name == "terrain-edit":
        y = samples[17]["elevation"]
        require(abs(samples[32]["elevation"] - y - 1.25) < 0.001
                and samples[65]["elevation"] == y, "wrong elevation after undo")
        before = image(root, 17)
        edit = difference(before, image(root, 48))
        undo = difference(before, image(root, 65))
        require(edit > 1 and edit > undo * 1.5, f"edit not visible: {edit}, undo: {undo}")
        result.update(edit_mae=edit, undo_mae=undo)
    elif name == "terrain-seam":
        a, mid, b = (rows[i]["eye"] for i in [1, 33, 65])
        require(a[0] < 0 < b[0] and a[2] > 0 > b[2] and mid[0] == mid[2] == 0,
                "did not cross both tile seams at their intersection")
    elif name == "terrain-walk":
        require(samples[1]["feet"][0] < -4 and samples[65]["feet"][0] > 4
                and max(s["river_depth"] for s in samples.values()) > 0.1,
                "did not cross stream")
        require(max(abs(s["feet"][1] - s["ground"]) for s in samples.values()) < 0.05,
                "feet separated from walkable mesh")
    elif wet:
        dry, peak, end = (samples[i] for i in [1, 120, 241])
        require(dry["trail_mm"] == end["trail_mm"] == 0 and peak["trail_mm"] > 2,
                "pool did not fill and dry")
        require(peak["rain"] > 80 and peak["film"] > 0.8 and peak["runoff"] > 0
                and peak["infiltration"] > 0, "storm did not reach the trail")
        require(peak["drops"] > 0 and peak["splash"] > 0 and peak["rings"] > 0,
                "rain, spray or waves missing")
        require(end["water"] < peak["water"] and end["rain"] == 0, "no drying")
        require(peak["sound"][0] > dry["sound"][0] and peak["rms"] > dry["rms"],
                "missing rain sound")
        result.update(trail_mm=peak["trail_mm"], impacts=peak["rings"],
                      peak_residual=max(abs(s["residual"]) for s in samples.values()))
    else:
        raise ValueError(name)
    return result, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs=8, type=Path)
    args = parser.parse_args()
    observations = {}
    results = {}
    builds = set()
    for root in args.runs:
        job = read(root / "run.json")
        require(job["scenario"]["game"] == "terrain-lab", "not a Terrain Lab run")
        builds.add((job["api"], job["executable_sha256"], job["assets_sha256"]))
        name = job["scenario"]["route"]
        require(name not in results, f"duplicate {name}")
        results[name], data = check(root, job)
        observations[name] = (root, data)
    require(len(builds) == 1, "mixed APIs, executable or assets")
    left, a = observations["terrain-rain"]
    right, b = observations["terrain-rain-gi"]
    require(a.keys() == b.keys(), "inconsistent sample frames")
    for n in a:
        for field in ["eye", "view_projection", "display", "scene", "tick", "clock", "jitter"]:
            require(a[n][field] == b[n][field], f"frame {n}: {field}")
        require(a[n]["state"].keys() == b[n]["state"].keys(), f"frame {n}: state fields")
        for field, value in a[n]["state"].items():
            if field not in ["ddgi", "lighting", "route", "wet_gi"]:
                require(value == b[n]["state"][field], f"frame {n}: {field}")
    mae = difference(image(left, 120), image(right, 120))
    require(mae > 0.1, "no visible change when enabling DDGI")
    print(json.dumps({"api": builds.pop()[0], "routes": results, "ddgi_mae": mae},
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
