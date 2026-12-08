"""Local material swap and translating diffuse board against a white receiver."""

import argparse
import json

import numpy as np

from natural_movies import capture, compose, blind_order, mean_reference
from initial_alpha import EVENT, FPS
from run import DEFAULT_FIXTURE, OUT, SHAPE, VIEWS, Y, display, write_json

BASE = OUT.parent / "local-response"
ROOT = BASE / "receiver-73"
# Choose the first site whose fixed-gain references show both parts of the
# physical effect. Do this before looking at either candidate response.
SITES = {
    "gallery": [
        (-5.2, 1.45, -2.85),
        (-4.8, 1.05, -2.7),
        (-5.8, 1.1, -2.4),
        (-5.4, 0.8, -3.15),
        (-4.4, 0.8, -2.5),
        (-3.3, 1.85, -3.15),
        (-5.8, 1.8, -3.15),
        (-4.5, 2.3, -2.85),
    ],
    "renderer": [
        (1.2, 2.1, -0.8),
        (1.5, 2.8, -0.9),
        (2.5, 1.6, -0.8),
        (0.2, 1.5, -0.8),
        (2.2, 2.4, -1.1),
        (-0.8, 2.5, -0.7),
    ],
}


def wall_regions(view, center):
    scene = json.loads((DEFAULT_FIXTURE / "scene/scene.json").read_bytes())
    camera = scene["settings"]["views"][view]
    eye = np.array(camera["position"])
    forward = np.array(camera["forward"])
    forward /= np.linalg.norm(forward)
    right = np.cross(forward, camera["up"])
    right /= np.linalg.norm(right)
    up = np.cross(right, forward)
    h, w = SHAPE
    row, col = np.indices(SHAPE)
    tan = np.tan(np.deg2rad(camera["vertical_fov_degrees"]) / 2.0)
    rays = (
        forward
        + ((2 * (col + 0.5) - w) / h * tan)[..., None] * right
        + ((h - 2 * (row + 0.5)) / h * tan)[..., None] * up
    )
    x, y, z = center
    distance = (x + 0.9 - eye[0] - 0.5 * (eye[1] - y)) / (
        rays[..., 0] + 0.5 * rays[..., 1]
    )
    hit = eye + distance[..., None] * rays
    shoulder = (distance > 0) & (hit[..., 1] > y + 0.25) & (hit[..., 1] < y + 1.25)
    chroma = np.array([1.0, -0.5, -0.5])
    a = shoulder & (abs(hit[..., 2] - (z - 1.0)) < 0.40)
    b = shoulder & (abs(hit[..., 2] - (z + 1.0)) < 0.40)
    far = (
        (row > h * 0.25)
        & (row < h * 0.40)
        & (col > w * 0.83)
        & (col < w * 0.95)
        & (abs(hit[..., 2] - z) > 2.2)
    )
    return {"old_red": (a, chroma), "new_red": (b, chroma), "unaffected_y": (far, Y)}


def audit(dest, step, control, count):
    rows = {}
    for elapsed in sorted({0, 60, 120, count - 1}):
        frame = EVENT + elapsed
        data = np.fromfile(dest / f"witness-{frame}.bin", "<u4").tolist()
        if step == "swap":
            expected = [1, 0, 2] if control else [2, 0, 1]
        elif control or elapsed == 0:
            expected = [1, 0, 0]
        elif elapsed == 60:
            expected = [0, 1, 0]
        else:
            expected = [0, 0, 1]
        if data[:3] != expected or len(data) != 4:
            raise ValueError(
                f"ray hits at A, midpoint, B: {data} expected {expected} ({dest})"
            )
        rows[elapsed] = data
    first = rows[count - 1][3]
    return dict(
        first_local_seconds=None if first == 0xFFFFFFFF else (first - EVENT) / FPS,
        ray_witnesses=rows,
    )


def take(view, step, center, dest, op, history, denom, phase, count):
    x, y, z = map(str, center)
    capture(
        BASE / "capture.exe",
        dest,
        view,
        op,
        history,
        denom,
        BOARD_X=x,
        BOARD_Y=y,
        BOARD_Z=z,
        BOARD_EVENT=step,
        BOARD_PHASE=phase,
        BOARD_FRAMES=str(count),
    )


def positions(view):
    # Preserve the original run directories and refine the strongest two-sided
    # color change measured in the independent swap references.
    yield from SITES[view]
    measured = []
    for site, center in enumerate(SITES[view], 1):
        record = ROOT / f"{view}-site-{site}/swap-contrast.json"
        if record.exists():
            contrast = json.loads(record.read_bytes())
            measured.append((min(-contrast["old_red"], contrast["new_red"]), center))
    if not measured:
        return
    _, (x, y, z) = max(measured)
    for radius in (0.25, 0.5):
        for dx, dy, dz in (
            (0, 0, 1), (0, 0, -1), (1, 0, 0), (-1, 0, 0),
            (0, 1, 0), (0, -1, 0), (1, 0, 1), (-1, 0, -1),
            (1, 0, -1), (-1, 0, 1), (0, 1, -1), (0, -1, 1),
        ):
            yield tuple(round(a + radius * d, 3) for a, d in zip((x, y, z), (dx, dy, dz)))


def references(view):
    for site, center in enumerate(positions(view), 1):
        regions = wall_regions(view, center)
        if any(mask.sum() < 200 for mask, axis in regions.values()):
            continue
        root = ROOT / f"{view}-site-{site}"
        pairs = {}
        for step in ("swap", "move"):
            before, after = (root / f"{step}-{p}" for p in ("before", "after"))
            for dest, phase in ((before, "before"), (after, "after")):
                take(view, step, center, dest, "alpha-lit", dest, 192, phase, 0)
            delta = display(mean_reference(after)).astype(float) - display(
                mean_reference(before)
            ).astype(float)
            contrast = {
                k: float((delta[m] @ axis).mean()) for k, (m, axis) in regions.items()
            }
            print(f"Reference {view}/{site}/{step}: {contrast}", flush=True)
            write_json(root / f"{step}-contrast.json", contrast)
            if contrast["old_red"] > -3 or contrast["new_red"] < 3:
                break
            pairs[step] = (before, after)
        if len(pairs) == 2:
            write_json(ROOT / f"{view}-fixture.json", dict(center=center, site=site))
            return center, regions, pairs
    raise ValueError(f"No visible old/new color-transfer reference in {view}")


def main(views=VIEWS):
    ROOT.mkdir(parents=True, exist_ok=True)
    order = blind_order(ROOT, {v: [1, 4] for v in VIEWS})
    for view in views:
        center, regions, pairs = references(view)
        for step, (before, after) in pairs.items():
            control = ROOT / f"{view}-{step}-control"
            take(view, step, center, control, "alpha-on", before, 4, "control", 121)
            reference = mean_reference(after) - mean_reference(before)
            endpoints = {
                name: float((reference[m] @ axis).mean())
                for name, (m, axis) in regions.items()
            }
            print(f"{view} {step} endpoint differences {endpoints}", flush=True)
            count = 3600 + (120 if step == "move" else 0)
            report = dict(
                unchanged_control=audit(control, step, True, 121),
                endpoint_differences=endpoints,
            )
            pair = []
            for n, denom in enumerate(order[view], 1):
                dest = ROOT / f"{view}-{step}-{n}"
                take(
                    view, step, center, dest, "alpha-on", before, denom, "track", count
                )
                report[str(n)] = audit(dest, step, False, count)
                pair.append(dest)
            compose(ROOT, view, step, before, after, pair, count, regions)
            metrics = json.loads((ROOT / f"{view}-{step}.json").read_bytes())
            for n, candidate in enumerate(metrics["candidates"], 1):
                detected = report[str(n)]["first_local_seconds"]
                report[str(n)]["seconds_after_detection_to_90"] = {
                    k: None if detected is None or v is None else v - detected
                    for k, v in candidate["first_90_seconds"].items()
                    if k != "unaffected_y"
                }
            write_json(ROOT / f"{view}-{step}-audit.json", report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--view", choices=VIEWS, help="capture only this view")
    args = parser.parse_args()
    main((args.view,) if args.view else VIEWS)
