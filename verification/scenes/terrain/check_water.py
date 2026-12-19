"""Check the registered Terrain Lab water diagnostics and full-rate surveys."""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

from check import require
from check_ground import FRAMES, survey


def image(root, n):
    with Image.open(root / f"{n:03}.png") as im:
        return np.asarray(im, dtype=np.int16)


def signal(rgb):
    return rgb[:, :, 2] - rgb[:, :, 0]


def diagnostics(root):
    # Thresholds are *display codes* for these locked cameras and exposures,
    # never estimates of physical extinction or centimetres of water.
    channels = ("shaded", "depth", "moisture", "film", "reflection",
                "transmission", "refraction", "turbidity", "shore")
    for site in ("pool", "bank", "stream"):
        reference = None
        for channel in channels:
            folder = root / f"{site}-{channel}"
            header, rows = survey(folder, channel=channel.capitalize())
            require(header.pop("water_view") == channel.capitalize()
                    and header["camera"].lower() == site and header["shadows"] == "Vsm"
                    and header["scene"] == "terrain-rain-gi", f"{folder}: wrong setup")
            capture = header, rows, (folder / "audio.f32").read_bytes()
            if reference is None:
                reference = capture
            require(capture == reference, f"{folder}: unregistered diagnostic")

    def area(site, n):
        depth = image(root / f"{site}-depth", n)
        return (signal(depth) > 28) & (depth[:, :, 1] > 16)

    # The forecourt includes one depression and no part of the permanent river.
    roi = np.s_[380:980, 200:1500]
    extent = {n: int(area("pool", n)[roi].sum()) for n in (1, 48, 120, 168, 210, 241)}
    require(extent[1] == 0 and 0 < extent[48] < extent[120] and extent[120] > 200000
            and extent[168] > extent[210] == extent[241] == 0,
            f"standing water did not advance and recede: {extent}")
    peak = area("pool", 120)[roi]

    def residual(channel, n):
        return float(signal(image(root / f"pool-{channel}", n))[roi][peak].mean())

    require(residual("film", 120) > 65 and residual("moisture", 210) > 55
            and residual("moisture", 210) - residual("film", 210) > 25
            and residual("moisture", 210) > residual("moisture", 241)
            > residual("moisture", 1), "wet stain lost or dried before the surface film")
    # A low-angle view should include a narrow film and a wider damp band.
    # Measure only land, excluding the water surface itself.
    river = area("bank", 1)
    damp, film = [int(((signal(image(root / f"bank-{c}", 1)) > 24) & ~river).sum())
                  for c in ("moisture", "film")]
    require(3000 < film < damp < river.sum(), f"broken bank: {film}, {damp}")
    clear = image(root / "bank-turbidity", 1)[river].mean(axis=0)
    storm = image(root / "bank-turbidity", 120)[river].mean(axis=0)
    require(clear[2] > clear[0] and storm[0] > storm[2], "silt did not respond to runoff")
    through = image(root / "bank-transmission", 1)[river].mean(axis=0)
    require(through[0] < through[1] < through[2], "unexpected clear-water attenuation")
    for c in ("reflection", "refraction"):
        colors = image(root / f"bank-{c}", 1)[river]
        require(colors.std(axis=0).max() > 8, f"uniform {c}")
    return dict(pool_pixels=extent, damp_bank=damp, bank_film=film,
                stain_after_rain=residual("moisture", 210),
                film_after_rain=residual("film", 210))


def continuous(root):
    # Coherent flashes and discontinuities at screen-space ray exits persist
    # in block means. Average down the gravel detail and sub-pixel jitter.
    report = {}
    for camera in ("grazing", "pan", "ford", "wade"):
        folder = root / f"d3d12-gi-{camera}"
        header, rows = survey(folder)
        require(len(rows) == 241 and header["camera"].lower() == camera
                and header["shadows"] == "Vsm", f"{camera}: wrong trajectory")
        signals = []
        for n in range(1, 242):
            with Image.open(folder / f"{n:03}.png") as im:
                small = im.convert("L").resize((80, 45), Image.Resampling.BOX)
                signals.append(np.asarray(small, dtype=np.float32))
        frames = np.stack(signals)
        # Compare temporal curvature at both margins with the interior.
        # A pan may legitimately move texture but must not flash at the edge.
        jumps = np.abs(np.diff(frames, n=2, axis=0))
        edges = jumps[:, :, [0, 1, 2, -3, -2, -1]]
        inner = jumps[:, :, 3:-3]
        edge = float(edges.mean(axis=(1, 2)).max())
        inside = float(inner.mean(axis=(1, 2)).max())
        require(edge < 5 + 3 * inside and edge < 22, f"{camera}: screen edge flash")
        require((frames == 0).mean() < 0.05, f"{camera}: black output")
        if camera == "grazing":
            # Fixed, rain-free camera. Check both animated detail and
            # stability of the spatially averaged brightness.
            change = np.abs(np.diff(frames, axis=0)).mean()
            require(change > 0.05 and np.max(np.abs(np.diff(frames.mean(axis=(1, 2))))) < 4
                    and inside < 8, "frozen or flashing reflected light")
        report[camera] = dict(max_edge_jump=edge, max_interior_jump=inside,
                              steps=rows[-1]["foot_impacts"])
    return report


def fallback(root):
    # A real reflection on the screen and terrain/sky alone should differ,
    # while preserving the same scene, simulation, exposure and sound.
    normal = root / "d3d12-gi-stream"
    terrain = root / "d3d12-gi-stream-terrain"
    h, rows = survey(normal)
    f, fallback_rows = survey(terrain, ssr=False)
    require(h.pop("ssr") and not f.pop("ssr") and h == f and rows == fallback_rows
            and len(rows) == 241 and h["camera"] == "Stream"
            and h["scene"] == "terrain-rain-gi" and h["shadows"] == "Vsm"
            and (normal / "audio.f32").read_bytes() == (terrain / "audio.f32").read_bytes(),
            "unregistered screen reflection comparison")
    deltas = {}
    for n in FRAMES:
        a, b = image(normal, n), image(terrain, n)
        deltas[n] = float(np.abs(a - b).mean())
        require(np.mean(np.all(b == 0, axis=2)) < 0.001 and b.std() > 5
                and 0.001 < deltas[n] < 4, f"missing or inconsistent fallback at {n}")
    return dict(rgb_mae=deltas)


def moonlight(root):
    """Evaluate actual studio metering, the disc and its reflection independently."""
    report = {}
    for site in ("grazing", "bank", "sky"):
        pair = []
        for name in ("moonless", "moon"):
            folder = root / f"{name}-{site}-1320"
            header, rows = survey(folder)
            require(len(rows) == 1 and header["auto_exposure"] and header["shadows"] == "Vsm"
                    and header["scene"] == "terrain-rain-gi" and header["camera"].lower() == site,
                    f"{folder}: expected a metered clear-night still")
            pair.append((header, rows[0], image(folder, 1)))
        (a, dark, off), (b, lit, on) = pair
        require(a == b and abs(a["compensation_ev"] + 0.33) < 1e-5
                and all(dark[k] == lit[k] for k in ("n", "sun", "eye", "pitch", "yaw", "rain", "ev"))
                and lit["sun"] == 1320 * 60 * 60_000 and lit["rain"] == 0 and lit["ev"] == 4,
                f"{site}: camera or exposure changed")
        horizontal = lit["direct_lux"] * lit["light_dir"][1]
        require(dark["direct_lux"] == 0 and dark["lit"] == 0 and lit["lit"] == 1
                and lit["moon"] == lit["light_dir"] and dark["sky_lux"] < lit["sky_lux"]
                and 0.05 < horizontal < 0.1, f"{site}: moon is not the key light")
        stats = dict(ev=lit["ev"], compensation=a["compensation_ev"], horizontal_lux=horizontal,
                     sky_lux=lit["sky_lux"], moonless_sky_lux=dark["sky_lux"])
        report[site] = stats
        if site == "bank":
            # The disc is out of frame. A brighter ground must come from the light.
            stats["ground_code_gain"] = float(on[540:].mean() - off[540:].mean())
            require(stats["ground_code_gain"] > 10, "moon failed to light the bank")
            continue

        # Project the angular cone onto both axes of the camera plane. For
        # each edge t the tangent plane through the eye satisfies
        # (axis.d - t * forward.d)^2 = sin(radius)^2 * (1 + t^2).
        # Filtering and saturation are allowed to widen the white patch.
        yaw, pitch = lit["yaw"], lit["pitch"]
        right = np.array([np.cos(yaw), 0, np.sin(yaw)])
        forward = np.array([np.sin(yaw)*np.cos(pitch), np.sin(pitch), -np.cos(yaw)*np.cos(pitch)])
        up = np.cross(right, forward)
        d = lit["moon"]
        z = np.dot(forward, d)
        sine = np.sin(np.radians(0.26))
        require(z > sine, "moon behind camera")
        scale = 540 * 1.84 / (z * z - sine * sine)
        axes = np.array([np.dot(right, d), -np.dot(up, d)])
        x, y = [960, 540] + axes * z * scale
        extent = 2 * scale * sine * np.sqrt(axes**2 + z*z - sine*sine)
        i, j = round(x), round(y)
        patch = on[j-16:j+16, i-16:i+16]
        yy, xx = np.where(patch.min(axis=2) >= 248)
        require(len(xx) > 0, f"{site}: missing lunar disc")
        size = [int(np.ptp(t)) + 1 for t in (xx, yy)]
        require(abs(xx.mean() + i - 15.5 - x) < 1 and abs(yy.mean() + j - 15.5 - y) < 1
                and all(e - 1.5 <= n <= e + 3 for n, e in zip(size, extent)),
                f"{site}: misplaced or missized lunar disc {size}")
        stats.update(projected_px=extent.tolist(), white_extent_px=size)
        if site == "grazing":
            strip = slice(i - 85, i + 85)
            stats["glint_pixels"] = int(np.sum(on[640:, strip].min(axis=2) > 210))
            require(stats["glint_pixels"] > 400 and off[640:, strip].max() < 100,
                    "missing moon path on the river")
        else:
            # Count isolated point sources away from mountains, horizon and disc.
            sky = off[20:400, 400:1520].mean(axis=2)
            peaks = (sky > 25) & (sky > np.roll(sky, 1, axis=1)) & (sky >= np.roll(sky, -1, axis=1))
            stats["moonless_star_peaks"] = int(peaks.sum())
            require(10 < stats["moonless_star_peaks"] < 600, "missing or oversized stars")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--diagnostics", type=Path)
    parser.add_argument("--moon", type=Path)
    parser.add_argument("--sequence", type=Path)
    parser.add_argument("--fallback", type=Path)
    args = parser.parse_args()
    result = {}
    if args.moon:
        result["moon"] = moonlight(args.moon)
    if args.diagnostics:
        result["diagnostics"] = diagnostics(args.diagnostics)
    if args.sequence:
        result["sequence"] = continuous(args.sequence)
    if args.fallback:
        result["fallback"] = fallback(args.fallback)
    if not result:
        parser.error("specify --moon, --diagnostics, --sequence or --fallback")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
