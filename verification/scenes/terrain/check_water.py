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


def bed_echo(rgb):
    # Compare oriented gradients on many cobbles, ignoring overall
    # brightness and small glints. Average 4x4 pixels before differencing.
    low = rgb.mean(axis=2, dtype=np.float32).reshape(270, 4, 480, 4).mean(axis=(1, 3))
    edges = np.stack((low[2:-2, 4:] - low[2:-2, :-4],
                      low[4:, 2:-2] - low[:-4, 2:-2]))
    # Centred 960-pixel strip, y=980..1059. Search above it for a second
    # copy shifted up 64..152 px along refraction (up to 24 px sideways).
    row = edges[:, 243:263, 118:358]
    norm = np.sqrt((row * row).sum())
    require(norm > 250, "no riverbed detail")
    peak = (-1, 0, 0)
    for dy in range(16, 39):
        for dx in range(-6, 7):
            test = edges[:, 243-dy:263-dy, 118+dx:358+dx]
            score = (row * test).sum() / (norm * max(np.sqrt((test * test).sum()), 1.0))
            peak = max(peak, (float(score), 4 * dx, -4 * dy))
    return peak


def stream_samples(root, count):
    rows = list(map(json.loads, (root / "grass.ndjson").read_text(encoding="utf8").splitlines()))
    require(len(rows) == count and all(r["frame"] == n and r["faults"] == 0
                                       for n, r in enumerate(rows, 1)), f"{root}: incomplete stream run")
    return rows


def stream_gallery(root):
    # The dry 60 Hz stream gallery holds each view for one second. The
    # echo test is specific to the shallow bed in the second view (F10).
    view = stream_samples(root, 360)[119]
    require(np.allclose([*view["eye"], view["yaw"], view["pitch"]],
                        [95.65, 0.88, -31.23, 1.08991, -0.27981], atol=0.001, rtol=0),
            f"{root}: unexpected shallows camera")
    for n in range(60, 361, 60):
        rgb = image(root, n)
        require(rgb.shape == (1080, 1920, 3) and rgb.std() > 12,
                f"{root}: wrong size or flat image at {n}")
        if n == 120:
            score, dx, dy = bed_echo(rgb)
            require(score < 0.18, f"duplicated bed along the lower edge ({dx}, {dy}): {score}")

    audio = np.fromfile(root / "audio.f32", "<f4")
    require(audio.size == 6 * 48000 * 2 and np.isfinite(audio).all()
            and np.abs(audio).max() < 1, "invalid stream audio")
    frames = audio.reshape(6, 60, 800, 2)
    power = np.mean(frames * frames, axis=2)
    require(power.min() > 1e-10, "missing stream audio frame or channel")
    rms = np.sqrt(power.mean(axis=(1, 2)))
    require(rms[3] > rms[2] * 1.05, "the rapid is not louder than the pool")
    return dict(bed_echo=score, offset_px=[dx, dy], rms=rms.tolist())


# The pair of boulders in the bottom half of the fixed F11 view.
ROCK_BOX = (320, 560, 1450, 740)


def rock_contact(rgb, frame):
    # F11, foreground rock pair. The red wet band is on the solid, the
    # narrow green contact on its water side and blue foam in the current.
    # Reject empty diagnostics, full-screen tints and a detached green edge.
    red, green, blue = rgb.transpose(2, 0, 1)
    wash = red - np.maximum(green, blue) > 33
    tilt = green - np.maximum(red, blue) > 25
    foam = blue - np.maximum(red, green) > 38
    near = np.zeros_like(wash)
    padded = np.pad(wash, 6)
    for i in range(13):
        near |= padded[i:i + wash.shape[0], 6:-6] | padded[6:-6, i:i + wash.shape[1]]
    counts = dict(wash=int(wash.sum()), tilt=int(tilt.sum()), foam=int(foam.sum()),
                  adjoining=int((near & tilt).sum()))
    require(100 < counts["wash"] < wash.size // 4 and 1000 < counts["foam"] < foam.size * 0.8,
            f"frame {frame}: missing or excessive wash/foam: {counts}")
    require(100 < counts["tilt"] < counts["wash"] and counts["adjoining"] >= 0.9 * counts["tilt"],
            f"frame {frame}: missing or disconnected rock contact: {counts}")
    return counts, wash


def stream_optics(root):
    # Reuse the dry gallery and keep each diagnostic in its own subdirectory.
    # The water channel may change the image, never the camera, time or audio.
    result = stream_gallery(root)
    channels = ("shaded", "depth", "reflection", "transmission", "refraction", "contact")
    folders = [root if name == "shaded" else root / name for name in channels]
    baseline = None
    for name, folder in zip(channels, folders):
        rows = stream_samples(folder, 360)
        require(all(r.pop("water_view", None) == name.capitalize() for r in rows),
                f"{folder}: wrong water view")
        capture = rows, (folder / "audio.f32").read_bytes()
        if baseline is None:
            baseline = capture
        require(capture == baseline, f"{folder}: unregistered water view")

    areas = []
    for frame in range(60, 361, 60):
        views = [image(folder, frame) for folder in folders]
        require(all(v.shape == (1080, 1920, 3) for v in views), "expected 1080p water views")
        if frame == 240:
            x, y, right, bottom = ROCK_BOX
            result["rock_contact_pixels"], _ = rock_contact(views[-1][y:bottom, x:right], frame)
        shaded, depth = views[:2]
        # Only use visibly resolved water. Unchanged sky can have the same
        # display hue as the depth legend, and contributes no evidence here.
        water = ((signal(depth) > 44) & (depth[:, :, 1] - depth[:, :, 0] > 20)
                 & (np.abs(depth - shaded).max(axis=2) > 22))
        areas.append(int(water.sum()))
        require(areas[-1] > 5000, f"no water signal in view {frame}")
        pixels = [v[water] for v in views]
        # Contact is intentionally blank over calm water. Check it above
        # in the rapid instead of comparing it with reflection on dark pools.
        for i, name in enumerate(channels[:-1]):
            for j in range(i):
                require(np.abs(pixels[i] - pixels[j]).mean() > 8,
                        f"view {frame}: indistinguishable {name} and {channels[j]}")
    result["water_pixels"] = areas
    return result


def surface_pattern(path):
    # F11 looks upstream through the gap between two large rocks.
    # Subtract a broad local mean to keep the drifting highlights and foam.
    with Image.open(path) as im:
        require(im.size == (1920, 1080), f"{path}: expected 1080p")
        field = np.asarray(im.crop((610, 538, 940, 760)).convert("L"), dtype=np.float32)
    low = field.reshape(111, 2, 165, 2).mean(axis=(1, 3))
    box = low.cumsum(axis=0).cumsum(axis=1)
    mean = (box[9:, 9:] + box[:-9, :-9] - box[9:, :-9] - box[:-9, 9:]) / 81
    return low[5:-4, 5:-4] - mean


def crest_motion(first, second):
    patch = first[6:-6, 6:-6]
    norm = np.sqrt((patch * patch).sum())
    require(norm > 100, "missing detail on the rapids")
    corr = np.empty((11, 11))
    for j in range(11):
        for i in range(11):
            region = second[1+j:1+j+patch.shape[0], 1+i:1+i+patch.shape[1]]
            corr[j, i] = (region * patch).sum() / (norm * max(np.sqrt((region * region).sum()), 1))
    dy, dx = np.unravel_index(corr.argmax(), corr.shape)
    return (dy - 5) * 2, corr[dy, dx] - corr[5, 5]


def rapid_samples(root, channel):
    rows = stream_samples(root, 600)
    require(all(r["water_view"] == channel for r in rows), f"{root}: expected {channel}")
    poses = np.array([[*r["eye"], r["yaw"], r["pitch"]] for r in rows])
    require(np.allclose(poses, [71.2, 0.22, -18.32, 0.81640, -0.08628], atol=0.001, rtol=0),
            f"{root}: unexpected or moving camera")


def rapids_contact(root):
    # A scrolling foam mask can pass the downstream test on a flat sheet.
    # Track the lower edge of the red wash on both boulders instead.
    rapid_samples(root, "Contact")
    heights = []
    adjacent = []
    for n in range(1, 601):
        with Image.open(root / f"{n:03}.png") as im:
            require(im.mode == "RGB" and im.size == (1920, 1080), f"{root}: expected RGB 1080p")
            counts, wash = rock_contact(np.asarray(im.crop(ROCK_BOX), dtype=np.int16), n)
        adjacent.append(counts["adjoining"] / counts["tilt"])
        x, y, _, bottom = ROCK_BOX
        line = np.where(wash, np.arange(y, bottom)[:, None], -1).max(axis=0)
        left, right = line[370-x:570-x], line[955-x:1295-x]
        require(min(np.mean(left >= 0), np.mean(right >= 0)) > 0.9,
                f"{root}: missing rock contact at frame {n}")
        heights.append([np.median(left), np.median(right)])
    excursion = np.ptp(heights, axis=0)
    steps = np.abs(np.diff(heights, axis=0)).max(axis=0)
    require(np.all(excursion >= 2) and np.all(steps <= 3),
            f"stationary or discontinuous waterline: {excursion=}, {steps=}")
    return dict(frames=len(heights), excursion_px=excursion.tolist(), max_step_px=steps.tolist(),
                min_adjoining_fraction=min(adjacent))


def rapids(root):
    rapid_samples(root, "Shaded")
    # Sample frame pairs over more than three phases of advection.
    # This checks apparent screen motion, not a physical flow measurement.
    pairs = [crest_motion(surface_pattern(root / f"{n:03}.png"),
                          surface_pattern(root / f"{n + 2:03}.png"))
             for n in range(31, 590, 19)]
    dy, gain = np.array(pairs).T
    toward_eye = float(np.mean(dy > 0))
    median_gain = float(np.median(gain))
    require(toward_eye >= 0.8 and median_gain > 0.08,
            f"rapids not moving downstream ({toward_eye=}, {median_gain=})")
    return dict(samples=len(pairs), toward_eye=toward_eye,
                median_dy_px=float(np.median(dy)), median_gain=median_gain)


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
    parser.add_argument("--stream-gallery", type=Path)
    parser.add_argument("--stream-optics", type=Path)
    parser.add_argument("--rapids", type=Path)
    parser.add_argument("--rapids-contact", type=Path)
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
    if args.stream_gallery:
        result["stream_gallery"] = stream_gallery(args.stream_gallery)
    if args.stream_optics:
        result["stream_optics"] = stream_optics(args.stream_optics)
    if args.rapids:
        result["rapids"] = rapids(args.rapids)
    if args.rapids_contact:
        result["rapids_contact"] = rapids_contact(args.rapids_contact)
    if not result:
        parser.error("specify --moon, --diagnostics, --sequence, --fallback, "
                     "--stream-gallery, --stream-optics, --rapids or --rapids-contact")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
