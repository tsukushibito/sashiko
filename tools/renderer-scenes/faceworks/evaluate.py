"""Paired, fixed-exposure full-frame, foreground and regional comparisons."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

import cv2
import numpy as np
from reference import SIZE, displayed, reference_rows
from shots import conditions

BACKGROUND = np.float16(13 / 255)
LUMA = np.array([.2126, .7152, .0722], "f")
# Fixed bounds, exclusive upper edges. Both sclera samples are inside the
# lid contour, checked by toggling skin and sclera diffusion independently.
REGIONS = {
    "ira-front": {
        "cheek": (1040, 516, 1190, 675), "nose": (816, 530, 1045, 699),
        "forehead": (810, 213, 1138, 355), "ear": (1230, 488, 1305, 714),
        "eyes": (738, 414, 1188, 506), "cornea": (1093, 438, 1140, 484),
    },
    "lee-front": {
        "cheek": (1035, 553, 1165, 676), "nose": (808, 483, 1055, 706),
        "forehead": (810, 190, 1110, 340), "ear": (1175, 433, 1304, 683),
    },
    "ira-eye": {
        "iris": (853, 449, 1121, 676), "sclera": (1145, 545, 1220, 615),
        "cornea": (859, 429, 1110, 620), "lashes": (695, 327, 1340, 442),
    },
    "ira-eye-angle": {"iris": (876, 448, 1070, 678), "sclera": (1174, 538, 1238, 615)},
    "ira-ear": {"ear": (628, 210, 1210, 897)},
    "lee-ear": {"ear": (603, 190, 1290, 919)},
}


def load(path):
    w, h = SIZE
    hdr = np.fromfile(path, "<f2").reshape(h, w, 4)[:, :, :3].astype("f")
    if not np.isfinite(hdr).all():
        raise ValueError(f"invalid HDR: {path}")
    return hdr


def ssim(a, b):
    """Local luminance SSIM with an 11x11 Gaussian window on displayed values."""
    def blur(values):
        return cv2.GaussianBlur(values, (11, 11), 1.5)

    ma, mb = blur(a), blur(b)
    va = np.maximum(0, blur(a*a) - ma*ma)
    vb = np.maximum(0, blur(b*b) - mb*mb)
    cov = blur(a*b) - ma*mb
    c1, c2 = (255 * .01)**2, (255 * .03)**2
    return ((2*ma*mb+c1) * (2*cov+c2) / ((ma*ma+mb*mb+c1) * (va+vb+c2))).clip(-1, 1)


def specular_center(y):
    # Use the dominant connected highlight, never a dark iris or skin pixel.
    peak = y.max()
    if peak <= 1:
        return None
    _, groups = cv2.connectedComponents((y >= max(1, .33 * peak)).astype("uint8"))
    row, col = np.unravel_index(np.argmax(y), y.shape)
    yy, xx = np.where(groups == groups[row, col])
    weights = y[yy, xx]
    return [float(np.average(x, weights=weights)) for x in (xx, yy)]


def metrics(reference, candidate, regions):
    ry, cy = reference @ LUMA, candidate @ LUMA
    similarity = ssim(displayed(reference) @ LUMA, displayed(candidate) @ LUMA)
    delta = np.abs(reference-candidate)
    luma_error = np.abs(ry-cy)
    foreground = (np.max(np.abs(reference-BACKGROUND), axis=2) > .0003) | (
        np.max(np.abs(candidate-BACKGROUND), axis=2) > .0003)
    if not foreground.any():
        raise ValueError("empty foreground")

    def measure(area):
        rgb = delta[area]
        return dict(rgb_mae=float(rgb.mean(dtype="d")),
                    rgb_rmse=float(np.sqrt(np.mean(rgb*rgb, dtype="d"))),
                    y_mae=float(luma_error[area].mean(dtype="d")),
                    ssim=float(similarity[area].mean(dtype="d")))

    output = {"frame": measure(np.s_[:, :]), "foreground": measure(foreground)}
    for name, (x0,y0,x1,y1) in regions.items():
        area = np.s_[y0:y1,x0:x1]
        output[name] = measure(area)
        if name == "cornea":
            a, b = specular_center(ry[area]), specular_center(cy[area])
            output[name].update(reference_peak=float(ry[area].max()), candidate_peak=float(cy[area].max()))
            output[name]["shift_px"] = float(np.linalg.norm(np.subtract(a,b))) if a and b else None
    return output


def average(shots):
    sections = sorted(set().union(*(item.keys() for item in shots)))
    summary = {}
    for section in sections:
        rows = [shot[section] for shot in shots if section in shot]
        summary[section] = dict(count=len(rows))
        for field in ("rgb_mae", "rgb_rmse", "y_mae", "ssim", "shift_px"):
            values = [r[field] for r in rows if r.get(field) is not None]
            if values:
                summary[section][field] = float(np.mean(values))
                if field == "shift_px":
                    summary[section]["matched_highlights"] = len(values)
    return summary


def review(work, results):
    """Keep all images local and reuse the already computed per-shot scores."""
    for name in [results["reference"], *results["variants"]]:
        if Path(name).name != name or name in ("", ".", "..") or "/" in name or "\\" in name:
            raise ValueError("review expects capture directory names directly under work")
    template = Path(__file__).with_name("review.html").read_text(encoding="utf8")
    data = json.dumps(results, allow_nan=False).replace("<", "\\u003c")
    (work / "review.html").write_text(template.replace("__DATA__", data), encoding="utf8")


def check_conditions(folder, shots):
    """Reject stale reference inputs and mismatched camera or light settings."""
    rows = folder / "shots.txt"
    if rows.is_file():
        if rows.read_text(encoding="ascii").splitlines() != reference_rows(shots).splitlines():
            raise ValueError(f"reference conditions changed: {rows}")
        return
    for shot in shots:
        path = folder / (shot["name"] + ".json")
        capture = json.loads(path.read_bytes())
        actual = capture["shot"]
        if (tuple(capture["extent"]) != SIZE or capture["lamp"] or
                actual["heads"] != 1 or actual["ambient"] != 1 or
                any(actual[k] != shot[k] for k in ("model", "name"))):
            raise ValueError(f"wrong capture settings: {path}")
        for key in ("eye", "target", "fov", "light"):
            if (np.shape(actual[key]) != np.shape(shot[key]) or
                    not np.allclose(actual[key], shot[key], atol=1e-7, rtol=1e-6)):
                raise ValueError(f"mismatched {key}: {path}")


def evaluate(work, reference, candidates, out, jobs):
    shots = list(conditions())
    for directory in (reference, *candidates):
        check_conditions(work / directory, shots)
    names = [s["name"] for s in shots]
    cv2.setNumThreads(1)

    def compare(name):
        view = name.rsplit("-", 1)[0]
        ref = load(work / reference / f"{name}.rgba16f")
        return {label: metrics(ref, load(work / label / f"{name}.rgba16f"), REGIONS.get(view, {}))
                for label in candidates}

    with ThreadPoolExecutor(jobs) as pool:
        pairs = dict(zip(names, pool.map(compare, names)))
    result = {"reference": reference, "resolution": SIZE, "regions": REGIONS, "variants": {}}
    for label in candidates:
        shots = {name: values[label] for name, values in pairs.items()}
        groups = {}
        for prefix in ("", "ira-", "lee-", "ira-eye-", "ira-ear-", "lee-ear-"):
            groups[prefix.rstrip("-") or "all"] = average(
                [values for name, values in shots.items() if name.startswith(prefix)])
        result["variants"][label] = dict(groups=groups, shots=shots)
        print(label, groups["all"]["foreground"])
    out.write_text(json.dumps(result, indent=2, allow_nan=False), encoding="utf8")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("candidates", nargs="+")
    parser.add_argument("--reference", default="nvidia")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--review", action="store_true", help="write work/review.html with a split view")
    args = parser.parse_args()
    data = evaluate(args.work, args.reference, args.candidates, args.output or args.work / "metrics.json", args.jobs)
    if args.review:
        review(args.work, data)
