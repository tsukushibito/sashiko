"""Check the selected fixture's signal in an existing run. Preserve the QA verdict."""
import argparse
import hashlib
import json
import math
from pathlib import Path


def outdoor(route, rows):
    states = [row["info"]["state"] for row in rows]
    for row, state in zip(rows, states):
        info = row["info"]
        if (state["cut"] and info["has_previous"]) or not all(
                math.isfinite(state[k]) and state[k] >= 0 for k in ("sky_lux", "direct_lux", "fog")):
            raise ValueError(f"invalid light or stale history at frame {info['frame']}")
        if not (math.isfinite(info["exposure"]) and info["exposure"] > 0):
            raise ValueError("invalid exposure")
    first, mid, last = states[0], states[32], states[-1]
    if route == "env-cycle":
        ok = (8 < first["solar_deg"] < 10 and states[16]["direct_lux"] > 80000
              and states[48]["sky_lux"] < 0.2 and states[56]["solar_deg"] < 0)
    elif route == "env-weather":
        ok = (mid["rain"] > 14 and first["cloud"] < mid["cloud"]
              and mid["direct_lux"] < first["direct_lux"] and states[48]["fog"] > first["fog"])
    elif route == "env-night":
        ok = (first["direct_lux"] == 0 < mid["direct_lux"]
              and rows[31]["info"]["exposure"] > rows[15]["info"]["exposure"])
    elif route == "env-moon":
        ok = first["moons"][0][2] == last["moons"][0][2] == 0 and mid["moons"][0][2] == 1
    elif route == "env-moons":
        ok = first["moons"][0][1] > 0 and 0 < first["moons"][1][1] < last["moons"][1][1]
    elif route == "env-stars":
        ok = first["density"] == 0 and last["density"] == 1 and last["stars"] == 65536
    elif route == "env-galaxy":
        ok = first["angle"] != last["angle"]
    elif route == "env-wind":
        ok = first["wind"][0] == 0 and states[16]["wind"][0] > 0 > states[48]["wind"][0]
    elif route == "env-gi":
        ok = not first["ddgi"]
        if not last["ddgi"]:
            raise ValueError("DDGI unavailable, only fallback was observed")
    else:
        raise ValueError("unknown environmental fixture")
    if not ok:
        raise ValueError(f"unexpected weather sequence for {route}")
    return {"min_sky_lux": min(s["sky_lux"] for s in states),
            "max_sky_lux": max(s["sky_lux"] for s in states)}


def star_footprint(folder, frame, extent):
    """Connected bright cores in the unobstructed upper third of the sky."""
    stem = folder / "frames" / f"{frame:06}"
    index = json.loads(stem.with_suffix(".json").read_bytes())
    info = index["info"]
    if (index["version"] != 1 or info["frame"] != frame or extent not in ([640, 360], [1280, 720])
            or any(info[k] != extent for k in ("display", "scene", "history"))
            or info["shadow"] != [512, 512]):
        raise ValueError("unexpected sky capture header")
    w, h = extent
    # QA frame v1 stores linear RGBA8 first, followed by scene, history and shadows.
    size = w * h * (68 if info["has_previous"] else 56) + 16 * 512 * 512
    with stem.with_suffix(".bin").open("rb") as stream:
        raw = stream.read(size + 1)
    if len(raw) != size or hashlib.sha256(raw).hexdigest() != index["sha256"]:
        raise ValueError("damaged sky capture")
    bright = {(i % w, i // w) for i in range(w * (h // 3))
              if max(raw[4 * i:4 * i + 3]) >= 80}
    regions = [[], [], []]
    while bright:
        x, y = bright.pop()
        group = [(x, y)]
        for u, v in group:
            for dx in (-1, 0, 1):
                for dy in (-1, 0, 1):
                    q = (u + dx, v + dy)
                    if q in bright:
                        bright.remove(q)
                        group.append(q)
        xs, ys = zip(*group)
        regions[3 * x // w].append(1 + max(max(xs) - min(xs), max(ys) - min(ys)))
    return [(len(r), sorted(r)[int(0.95 * len(r))] if r else 0) for r in regions]


def check(folder):
    def read(name):
        return json.loads((folder / name).read_bytes())

    scenario = read("run.json")["scenario"]
    summary = read("summary.json")
    rows = [json.loads(line) for line in (folder / "samples.ndjson").read_bytes().splitlines()]
    count = 65 if scenario["route"].startswith("env-") else 8
    if (scenario["game"] != "frame-scene" or scenario["warmup"] or scenario["frames"] != count
            or [r["info"]["frame"] for r in rows] != list(range(1, count + 1))
            or summary["checked"] != count or summary["missing"]
            or summary["verdict"] not in ("PASS", "REVIEW")):
        raise ValueError("expected a complete QA run of one fixture")
    route = scenario["route"]
    measurements = [r["metrics"] for r in rows]
    for row, m in zip(rows, measurements):
        info = row["info"]
        w, h = info["display"]
        if not m["covered"] or m["black_pixels"] == w * h or m["white_pixels"] == w * h:
            raise ValueError(f"empty render at frame {info['frame']}")
    if route.startswith("env-"):
        signal = outdoor(route, rows)
        if route in ("env-stars", "env-galaxy"):
            extent = scenario["extent"]
            if route == "env-stars" and any(n for n, _ in star_footprint(folder, 1, extent)):
                raise ValueError("bright stars survived the zero-density setting")
            cores = star_footprint(folder, 65 if route == "env-stars" else 32, extent)
            if any(n < 10 or p95 > 3 for n, p95 in cores):
                raise ValueError(f"missing or oversized stellar cores (count, p95 px): {cores}")
            signal["stellar_cores_count_p95_px"] = cores
    elif route == "cut":
        # The two views overlap. The cut must invalidate even their shared pixels.
        if rows[3]["info"]["eye"] == rows[4]["info"]["eye"]:
            raise ValueError("camera did not move")
        for row, m in zip(rows, measurements):
            info = row["info"]
            previous = info["frame"] not in (1, 5)
            if info["has_previous"] != previous or bool(m["reused_history"]) != previous:
                raise ValueError(f"unexpected history at frame {info['frame']}")
        signal = {"reused_history": [m["reused_history"] for m in measurements]}
    else:
        key = {"motion": "max_motion_px", "lod": "lod_changes", "shadow": "mean_sun_change"}[route]
        peak = max(m[key] for m in measurements[1:])
        if peak <= (1 if route == "motion" else 0):
            raise ValueError(f"missing {route} signal on the GPU")
        signal = {"peak": {key: peak}}
    return dict(route=route, verdict=summary["verdict"], reviews=summary["reviews"], **signal)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    try:
        print(json.dumps(check(parser.parse_args().run)))
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
