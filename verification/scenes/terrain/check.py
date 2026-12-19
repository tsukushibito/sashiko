"""Cross-check committed QA observations and images for one renderer API."""
import argparse
import hashlib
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


def native_planes(root, n):
    # QA archive v1 stores Color, Scene, Depth, Motion, Identity then Sun.
    meta = read(root / "frames" / f"{n:06}.json")
    raw = (root / "frames" / f"{n:06}.bin").read_bytes()
    require(meta["version"] == 1 and hashlib.sha256(raw).hexdigest() == meta["sha256"],
            f"{root.name}: invalid archive {n}")
    w, h = meta["info"]["scene"]
    dw, dh = meta["info"]["display"]

    def plane(offset, kind, lanes=1):
        return np.frombuffer(raw, dtype=kind, offset=dw*dh*4 + w*h*offset,
                             count=w*h*lanes).reshape(h, w, lanes)

    return (plane(8, "<f4")[:, :, 0], plane(12, "<f2", 4), plane(20, "<u4")[:, :, 0],
            plane(24, "<f2", 4))


def sun_plane(root, n):
    return native_planes(root, n)[3].reshape(-1, 4).astype(np.float32)


def puddle_history(root, rows):
    # Isolate the first road depression by its world coordinates. A rising
    # stage keeps XZ fixed and changes Y, independently of camera jitter.
    counts, worst = {}, 0.
    for start, end in ((36, 38), (54, 56), (186, 189)):
        level = None
        for n in range(start, end + 1):
            depth, motion, token, _ = native_planes(root, n)
            w, h = rows[n]["scene"]
            y, x = np.where(token == 15)
            clip = np.column_stack(((x + 0.5)*2/w - 1, (y + 0.5)*2/h - 1,
                                    depth[y, x], np.ones(x.size)))
            world = clip @ np.linalg.inv(rows[n]["view_projection"])
            world /= world[:, 3:4]
            local = np.linalg.norm(world[:, [0, 2]] - [-4.8125, 3.5625], axis=1) < 0.75
            surface = world[local]
            x, y = x[local], y[local]
            m = motion[y, x].astype(np.float64)
            valid = m[:, 2] > 0.
            counts[n] = [x.size, int(valid.sum())]
            if not x.size:
                continue
            require(np.isfinite(m).all() and np.ptp(surface[:, 1]) < 0.0002,
                    f"{root.name} {n}: mismatched puddle levels")
            current = np.median(surface[:, 1])
            if level is not None:
                require((n <= 56 and current > level and 0 < valid.sum() < x.size)
                        or (n >= 187 and current < level and valid.all()),
                        f"{root.name} {n}: old history crossed the wet edge")
                surface[:, 1] = level
                prior = surface @ rows[n-1]["view_projection"]
                projected = (prior[:, :2]/prior[:, 3:4] + 1) * [w/2, h/2]
                reference = projected - np.column_stack((x + 0.5, y + 0.5))
                worst = max(worst, float(np.abs(reference[valid] - m[valid, :2]).max()))
                require(worst < 0.02, f"{root.name} {n}: wrong previous water height")
            level = current
    require(counts[36][0] == counts[189][0] == 0 and counts[37][0] > 0
            and counts[37][1] == 0 and counts[54][0] > 1000 and counts[188][0] > 0,
            f"unexpected water history: {counts}")
    return dict(pool_and_history_pixels=counts, reprojection_error_px=worst)


def water_receivers(root, rows):
    # Check each water type in isolation. A persistent projection error on a
    # small surface can remain invisible to a whole-frame outlier detector.
    areas = {}
    worst = 0.
    for n in (1, 70, 71, 119, 120, 121, 165, 166, 211, 241):
        depth, motion, token, sun = native_planes(root, n)
        w, h = rows[n]["scene"]
        a, b, c, d = np.linalg.inv(np.asarray(rows[n]["view_projection"]))[:, 3]
        y, x = np.indices((h, w))
        reciprocal_w = a*((x+0.5)*2/w-1) + b*((y+0.5)*2/h-1) + c*depth + d
        river, pools = token == 14, token == 15
        areas[n] = int(pools.sum())
        require(river.any(), f"{n}: stream lost")
        for mask in (river, pools):
            if not mask.any():
                continue
            error = np.abs(motion[:, :, 3][mask]*reciprocal_w[mask] - 1.)
            require(np.isfinite(error).all() and error.max() < 0.004,
                    f"{root.name} {n}: water motion differs from resolved depth")
            worst = max(worst, float(error.max()))
            response = sun[mask]
            require(np.all(response[:, 3] == 1) and np.all((response[:, 0] >= 0) &
                                                            (response[:, 0] <= 1)),
                    f"{root.name} {n}: missing VSM receiver on water")
        ground = (token > 0) & (token <= 6)
        require(np.any(sun[:, :, 3][ground] == 1), f"{n}: missing bed receivers")
    require(areas[1] == 0 and areas[120] > 1000 and areas[166] < areas[120]
            and areas[241] < areas[166], "pool coverage failed to advance and recede")
    return {"pool_pixels": areas, "max_water_motion_depth_error": worst}


def check(root, job):
    name = job["scenario"]["route"]
    summary = read(root / "summary.json")
    wet = name in ("terrain-water", "terrain-rain", "terrain-rain-gi")
    total = 241 if wet else 65
    require(summary["verdict"] == "PASS" and summary["checked"] == total
            and not summary["missing"], f"{root.name} {summary}")
    with (root / "samples.ndjson").open(encoding="utf-8") as file:
        records = [json.loads(line) for line in file]
    rows = {n: record["info"] for n, record in enumerate(records, 1)}
    for n, record in enumerate(records, 1):
        v = record["info"].get("vsm")
        m = record["metrics"]
        require(v and v["resident"] == min(v["capacity"], v["requested"]) > 0
                and v["written"] and not (v["invalid_depth"] or v["invalid_mapping"])
                and v["missing"] == v["requested"] - v["resident"],
                f"{name} {n}: VSM page allocation or depth")
        require(sum(m["vsm_levels"]) == m["shadow_samples"] > 0
                and not any(m["cascade_pixels"]) and not m["vsm_missing"],
                f"{name} {n}: unresolved VSM receiver or wrong lighting variant")
        require(v["border_pairs"] > 0 and v["border_mismatches"] * 100 < v["border_pairs"],
                f"{name} {n}: inconsistent adjacent VSM pages")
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
        require(s["basins"] > 2 and 0 <= s["turbidity"] <= 1, f"{name} {n}: basin state")
        if name != "terrain-walk":
            require(not s["foot_impacts"] and not s["foot_sprays"], f"{name} {n}: false step")
        if not wet:
            require(not s["rain_impacts"], f"{name} {n}: false rain contact")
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
        for a, b in [(16, 33), (17, 49), (17, 65)]:
            require(all(rows[a][key] == rows[b][key] for key in ("jitter", "view_projection")),
                    f"unregistered sun comparison {a}, {b}")
        delta = difference(sun_plane(root, 16)[:, 0], sun_plane(root, 33)[:, 0])
        require(delta > 0.001, "no change in shadow visibility after edit")
        before_sun = sun_plane(root, 17)
        for n in (49, 65):
            require(np.array_equal(before_sun, sun_plane(root, n)), f"stale shadow at {n}")
        result.update(edit_mae=edit, undo_mae=undo, sun_edit_mae=delta)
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
        require(samples[65]["foot_impacts"] > 0
                and samples[65]["foot_sprays"] >= samples[65]["foot_impacts"],
                "missing water contact while crossing")
    elif wet:
        if name == "terrain-water":
            result.update(water_receivers(root, rows))
            result.update(puddle_history(root, rows))
        dry, peak, end = (samples[i] for i in [1, 120, 241])
        require(dry["trail_mm"] == end["trail_mm"] == 0 and peak["trail_mm"] > 2,
                "pool did not fill and dry")
        require(peak["rain"] > 80 and peak["film"] > 0.8 and peak["runoff"] > 0
                and peak["infiltration"] > 0, "storm did not reach the trail")
        require(peak["drops"] > 0 and peak["splash"] > 0 and peak["rings"] > 0,
                "rain, spray or waves missing")
        require(0 == dry["volume_samples"] < samples[40]["volume_samples"]
                < samples[50]["volume_samples"] < peak["volume_samples"]
                and peak["secondary"] > peak["splash"] and end["volume_samples"] == 0,
                "missing rain density range, secondary spray or dry transition")
        require(peak["rain_impacts"] > 0 and peak["turbidity"] > dry["turbidity"]
                and peak["turbidity"] > end["turbidity"], "no sediment response")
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
