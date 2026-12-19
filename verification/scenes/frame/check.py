"""Check the selected fixture's signal in an existing run. Preserve the QA verdict."""
import argparse
import hashlib
import json
import math
import statistics
import struct
from pathlib import Path


RAIN = {"env-rain": (False, False), "env-rain-gi-fixed": (True, False), "env-rain-gi": (True, True)}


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
    elif route in RAIN:
        for state in states:
            if (state["ddgi"], state["wet_gi"]) != RAIN[route]:
                raise ValueError(f"wrong indirect lighting or DDGI fallback for {route}")
        return rain(states)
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


def capture(folder, frame, extent):
    """Read the complete QA v1 record and verify the hash before inspecting a plane."""
    stem = folder / "frames" / f"{frame:06}"
    index = json.loads(stem.with_suffix(".json").read_bytes())
    info = index["info"]
    if (index["version"] != 1 or info["frame"] != frame or extent not in ([640, 360], [1280, 720])
            or any(info[k] != extent for k in ("display", "scene", "history"))
            or info["shadow"] != [512, 512]):
        raise ValueError("unexpected outdoor capture header")
    w, h = extent
    # QA frame v1 stores linear RGBA8 first, followed by scene, history and shadows.
    size = w * h * (68 if info["has_previous"] else 56) + 16 * 512 * 512
    with stem.with_suffix(".bin").open("rb") as stream:
        raw = stream.read(size + 1)
    if len(raw) != size or hashlib.sha256(raw).hexdigest() != index["sha256"]:
        raise ValueError("damaged outdoor capture")
    return index, raw


def rain(states):
    """The weather clock accelerates independently of the real-time impacts."""
    s = [state["storm"] for state in states]
    for i, (state, sample) in enumerate(zip(states, s)):
        if (state["cut"] != (i == 0) or sample["ssr"] or sample["faults"] or sample["rejected"]
                or sample["shelter"] != 0 or not 0 <= sample["pool_mm"] <= 2
                or len(sample["receivers"]) != 6 or len(sample["gains"]) != 2
                or not all(0 <= x <= 1 for x in [sample["film"], sample["rms"],
                                                 *sample["gains"], *sample["receivers"]])):
            raise ValueError(f"invalid precipitation or audio at frame {i + 1}")
    if not (states[16]["rain"] == states[112]["rain"] == 0 < states[32]["rain"] < states[64]["rain"]
            and states[16]["direct_lux"] > states[64]["direct_lux"]
            and s[16]["film"] == 0 < s[32]["film"] < s[64]["film"] == 1
            and s[32]["pool_mm"] == 0 < s[64]["pool_mm"] < s[112]["pool_mm"]
            and s[32]["receivers"][0] < s[32]["receivers"][1] < s[32]["receivers"][4]
            and min(s[64]["receivers"]) == 1 and max(s[224]["receivers"]) == 0
            and s[112]["drops"] > 0 and s[172]["drops"] == s[172]["splashes"] == 0
            and s[172]["ripples"] > 0 == s[204]["ripples"]
            and s[172]["pool_mm"] == s[204]["pool_mm"] > s[224]["pool_mm"] > 0
            and s[240]["pool_mm"] == s[240]["film"] == 0):
        raise ValueError("missing onset, delayed impact, persistence or drying")
    if not (s[16]["rms"] == s[240]["rms"] == 0 < s[32]["rms"] < s[64]["rms"]
            and s[64]["gains"][0] > 0.9 and s[64]["gains"][1] > 0.1
            and s[112]["gains"][0] == 0 < s[112]["gains"][1]
            and all(r["rms"] > 0 for r in s[32:205])):
        raise ValueError("rain or wind audio missing")
    peaks = {k: max(r[k] for r in s) for k in ("drops", "hits", "splashes", "ripples", "rms")}
    if any(peaks[k] < limit for k, limit in (("drops", 250), ("hits", 4), ("splashes", 40),
                                            ("ripples", 10))):
        raise ValueError(f"weak or missing storm signal: {peaks}")
    return {"peak": peaks}


def rain_receivers(folder, gi):
    """Compare the same visible objects in near-matched light on either side of the storm."""
    w, h = 640, 360
    names = ("stone", "leaves", "grass", "white")

    def samples(frame):
        index, raw = capture(folder, frame, [w, h])
        info = index["info"]
        sky = info["state"]["sky_lux"]
        scale = info["exposure"] * sky
        if not math.isfinite(scale) or scale <= 0:
            raise ValueError("invalid reference lighting")
        lookup = {p["token"]: p["object"] for p in index["parts"] if p["object"] in names}
        result = {name: {} for name in names}
        for i in range(w * h):
            name = lookup.get(struct.unpack_from("<I", raw, 24 * w * h + 4 * i)[0] & 0xffffff)
            if name:
                rgb = struct.unpack_from("<eee", raw, 4 * w * h + 8 * i)
                result[name][i] = sum(rgb) / scale
        return result

    wet, dry = samples(29), samples(211)
    medians = {}
    for name in names:
        a, b = wet[name], dry[name]
        ratios = [a[i] / b[i] for i in a.keys() & b.keys() if b[i] > 0]
        if len(ratios) < 500:
            raise ValueError(f"insufficient shared surface for {name}")
        medians[name] = statistics.median(ratios)
    if gi:
        # Even the dry white patch has different probe history at 29 and
        # 211. Report that ratio, and test the bounce at matching ticks below.
        if not all(math.isfinite(r) and r > 0 for r in medians.values()):
            raise ValueError("invalid DDGI receiver")
    elif not (0.97 < medians["white"] < 1.03 and
            all(0.7 < medians[name] < 0.96 for name in ("stone", "leaves", "grass"))):
        raise ValueError(f"unexpected rain receiver shading: {medians}")
    return medians


def rain_pixels(folder, gi):
    """Compare linear scene colors on actual ground pixels, removing pre-exposure."""
    w, h = 640, 360
    # Color, scene (half RGBA), depth and motion precede the 32-bit IDs.
    def ground(frame, boxes):
        index, raw = capture(folder, frame, [w, h])
        info = index["info"]
        token = next(p["token"] for p in index["parts"] if p["object"] == "ground")
        regions = []
        for x0, y0, x1, y1 in boxes:
            values = {}
            for y in range(y0, y1):
                for i in range(y * w + x0, y * w + x1):
                    if struct.unpack_from("<I", raw, 24 * w * h + 4 * i)[0] & 0xffffff == token:
                        rgb = struct.unpack_from("<eee", raw, 4 * w * h + 8 * i)
                        values[i] = tuple(c / info["exposure"] for c in rgb)
            if len(values) < (x1 - x0) * (y1 - y0) // 2:
                raise ValueError(f"ground obscured at frame {frame}")
            regions.append(values)
        return info, regions

    # The band and weather clock are frozen and there are no more sprites.
    # Matched jitter makes it possible to compare the ring signal against a
    # quiet patch of wet soil. Read the opaque plane before temporal resolve.
    boxes = [(40, 225, 211, 285), (425, 224, 596, 285), (20, 307, 169, 350)]
    a, rings = ground(173, boxes)
    b, still = ground(205, boxes)
    if (a["jitter"] != b["jitter"] or a["eye"] != b["eye"]
            or a["state"]["time"]["weather"] != b["state"]["time"]["weather"]):
        raise ValueError("unmatched water observations")
    changed = []
    for p, q in zip(rings, still):
        changed.append(sum(max(abs(u - v) for u, v in zip(p[i], q[i])) > 30 for i in p.keys() & q.keys()))
    if changed[0] + changed[1] < 12 + 4 * changed[2]:
        raise ValueError(f"no localized ripple signal: {changed}")

    # Sunny before/after holds. A drying puddle stays dark after surrounding
    # soil has recovered. All three frames use the same sample jitter.
    brightness = []
    for frame in (17, 225, 241):
        _, patches = ground(frame, [(118, 232, 183, 261), (54, 309, 95, 320)])
        brightness.append([statistics.median(map(sum, region.values())) for region in patches])
    first, wet, last = brightness
    if not (wet[0] < first[0] * 0.65 and 0.9 < wet[1] / first[1] < 1.1
            and all(0.97 < after / before < 1.03 for before, after in zip(first, last))):
        raise ValueError(f"unexpected wet/dry shading: {brightness}")
    return {"ripple_pixels": changed, "wet_dry_ratio": wet[0] / first[0],
            "receiver_ratios": rain_receivers(folder, gi)}


def star_footprint(folder, frame, extent):
    """Connected bright cores in the unobstructed upper third of the sky."""
    _, raw = capture(folder, frame, extent)
    w, h = extent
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


def bounce(folder, fixed):
    """Same substrate, particles, camera and light. Only the ray albedo changes."""
    a, b = [json.loads((path / "run.json").read_bytes()) for path in (folder, fixed)]
    keys = ("api", "assets_sha256", "executable_sha256", "shaders_sha256")
    if (a["scenario"]["route"] != "env-rain-gi" or b["scenario"]["route"] != "env-rain-gi-fixed"
            or any(a[k] != b[k] for k in keys)):
        raise ValueError("expected matching wet and fixed DDGI captures")
    check(fixed)
    ratios = []
    for n in (17, 173, 241):
        frames = [capture(path, n, [640, 360]) for path in (folder, fixed)]
        left, right = [index["info"] for index, _ in frames]
        if (left["state"].get("wet_gi") is not True or right["state"].get("wet_gi") is not False
                or left["view_projection"] != right["view_projection"]
                or left["state"] != dict(right["state"], wet_gi=True)):
            raise ValueError(f"mismatched DDGI inputs at {n}")
        # White does not receive rain. Use overlapping visible pixels before TAA.
        samples = []
        for index, raw in frames:
            token = next(p["token"] for p in index["parts"] if p["object"] == "white")
            scale = index["info"]["exposure"]
            samples.append({i: sum(struct.unpack_from("<eee", raw, 4 * 640 * 360 + 8 * i)) / scale
                            for i in range(640 * 360)
                            if struct.unpack_from("<I", raw, 24 * 640 * 360 + 4 * i)[0] & 0xffffff == token})
        wet, dry = samples
        values = [wet[i] / dry[i] for i in wet.keys() & dry.keys() if dry[i] > 0]
        if len(values) < 500:
            raise ValueError("missing white receiver")
        ratios.append(statistics.median(values))
    before, during, after = ratios
    if not (0.99 < before < 1.01 and 0 < during < 0.95 and during + 0.05 < after < 1.03):
        raise ValueError(f"missing wet bounce or recovery on white: {ratios}")
    return ratios


def check(folder, fixed=None):
    def read(name):
        return json.loads((folder / name).read_bytes())

    scenario = read("run.json")["scenario"]
    summary = read("summary.json")
    rows = [json.loads(line) for line in (folder / "samples.ndjson").read_bytes().splitlines()]
    count = 65 if scenario["route"].startswith("env-") else 8
    if scenario["route"] in RAIN:
        count = 241
    if (scenario["game"] != "frame-scene" or scenario["warmup"] or scenario["frames"] != count
            or [r["info"]["frame"] for r in rows] != list(range(1, count + 1))
            or summary["checked"] != count or summary["missing"]
            or summary["verdict"] not in ("PASS", "REVIEW")):
        raise ValueError("expected a complete QA run of one fixture")
    route = scenario["route"]
    if fixed and route != "env-rain-gi":
        raise ValueError("--fixed-gi requires env-rain-gi")
    measurements = [r["metrics"] for r in rows]
    for row, m in zip(rows, measurements):
        info = row["info"]
        w, h = info["display"]
        if not m["covered"] or m["black_pixels"] == w * h or m["white_pixels"] == w * h:
            raise ValueError(f"empty render at frame {info['frame']}")
    if route.startswith("env-"):
        signal = outdoor(route, rows)
        if route in RAIN:
            signal.update(rain_pixels(folder, route != "env-rain"))
            if fixed:
                signal["white_wet_over_fixed"] = bounce(folder, fixed)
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
    parser.add_argument("--fixed-gi", type=Path, help="matching env-rain-gi-fixed capture")
    args = parser.parse_args()
    try:
        print(json.dumps(check(args.run, args.fixed_gi)))
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
