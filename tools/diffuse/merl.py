"""Fit shared GGX plus four diffuse models to the MERL 2023 archive, using angular holdouts."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

import numpy as np
from PIL import Image, ImageDraw
from scipy.optimize import least_squares

from reference import MODELS, diffuse, geometry, specular, vector
from capture import srgb

REPRESENTATIVES = ("beige-fabric", "blue-rubber", "green-latex", "gray-plastic")
ARCHIVE_MD5 = "7141af4c12b4c4feed299769260b3604"


def lookup(table, light, view):
    half = light + view
    half /= np.linalg.norm(half, axis=-1, keepdims=True)
    theta = np.arccos(np.clip(half[..., 2], -1, 1))
    phi = np.arctan2(half[..., 1], half[..., 0])
    projected = light[..., 0] * np.cos(phi) + light[..., 1] * np.sin(phi)
    dx = projected * np.cos(theta) - light[..., 2] * np.sin(theta)
    dy = light[..., 1] * np.cos(phi) - light[..., 0] * np.sin(phi)
    difference = np.arccos(np.clip(np.sum(half * light, axis=-1), -1, 1))
    phi_d = np.arctan2(dy, dx)
    phi_d = np.where(phi_d < 0, phi_d + np.pi, phi_d)
    indices = [
        np.sqrt(theta / (np.pi / 2)) * 90,
        difference / (np.pi / 2) * 90,
        phi_d / np.pi * 180,
    ]
    h, d, p = [np.clip(x.astype(int), 0, n - 1) for x, n in zip(indices, (90, 90, 180))]
    return table[:, h, d, p].T * (np.array([1, 1.15, 1.66]) / 1500)


def grid():
    ti, to, ph = np.meshgrid(
        np.arange(2, 89, 8), np.arange(2, 89, 8), np.arange(0, 181, 15), indexing="ij"
    )
    ti, to, ph = (x.ravel() for x in (ti, to, ph))
    keep = ti <= to  # Isotropy and reciprocity; never split reciprocal configurations.
    ti, to, ph = (x[keep] for x in (ti, to, ph))
    hold = (ti // 24 + 2 * (to // 24) + 3 * (ph // 45)) % 5 == 0
    return vector(np.radians(ti), 0), vector(np.radians(to), np.radians(ph)), hold


def subset(g, mask):
    return tuple(x[mask] for x in g)


def log_value(x):
    return np.log1p(x / 0.01)


def fit(name, g, rgb, held):
    valid = np.isfinite(rgb).all(axis=1) & (rgb >= 0).all(axis=1)
    train, test = valid & ~held, valid & held
    if not train.any() or not test.any():
        raise ValueError(name)
    gt, observed = subset(g, train), log_value(rgb[train])

    def shared_residual(p):
        total = specular(gt, p[3:6], p[6]) + diffuse("lambert", gt, p[:3], p[3:6], 0)
        return (log_value(total) - observed).ravel()

    base = least_squares(
        shared_residual, [0.2] * 3 + [0.04] * 3 + [0.35], bounds=(0, 1)
    ).x
    f0, rough = base[3:6], base[6]
    fixed = specular(gt, f0, rough)
    rows = []
    for model in MODELS:

        def residual(p):
            return (
                log_value(fixed + diffuse(model, gt, p[:3], f0, p[-1], rough)) - observed
            ).ravel()

        if model == "lambert":
            params = [*base[:3], 0.0]
        else:
            # The Chan curve has a flat smooth region; start in more than one basin.
            fits = [
                least_squares(residual, [*base[:3], r], bounds=(0, 1))
                for r in (0.25, 0.8)
            ]
            params = min(fits, key=lambda fit: fit.cost).x
        ge = subset(g, test)
        prediction = specular(ge, f0, rough) + diffuse(
            model, ge, np.array(params[:3]), f0, params[3], rough
        )
        rows.append(
            dict(
                material=name,
                model=model,
                train=int(train.sum()),
                held=int(test.sum()),
                rmse=float(np.mean((prediction - rgb[test]) ** 2) ** 0.5),
                log_rmse=float(
                    np.mean((log_value(prediction) - log_value(rgb[test])) ** 2) ** 0.5
                ),
                albedo=list(params[:3]),
                diffuse_roughness=params[3],
                f0=list(f0),
                specular_roughness=rough,
            )
        )
    return rows


def charts(table, rows, output):
    # Orthographic sphere. Rotate directions into a local frame at each visible texel.
    yy, xx = np.mgrid[-1:1:160j, -1:1:160j]
    mask = xx * xx + yy * yy < 0.99
    normal = np.stack(
        [xx[mask], -yy[mask], np.sqrt(1 - xx[mask] ** 2 - yy[mask] ** 2)], 1
    )
    tangent = np.cross([0, 1, 0], normal)
    tangent /= np.linalg.norm(tangent, axis=1, keepdims=True)
    frame = np.stack([tangent, np.cross(normal, tangent), normal], 1)
    light = frame @ vector(np.radians(55), np.radians(135))
    view = frame @ [0.0, 0.0, 1.0]
    lit = light[:, 2] > 0
    light, view = light[lit], view[lit]
    g = geometry(light, view)
    angles = np.arange(0, 86)
    l = vector(np.radians(angles), 0)
    v = vector(np.radians(np.full_like(angles, 40)), np.pi)
    gcurve = geometry(l, v)
    spheres = [lookup(table, light, view)]
    curves = [lookup(table, l, v)]
    for row in rows:
        for geom, dest in [(g, spheres), (gcurve, curves)]:
            dest.append(
                specular(geom, np.array(row["f0"]), row["specular_roughness"])
                + diffuse(
                    row["model"],
                    geom,
                    np.array(row["albedo"]),
                    np.array(row["f0"]),
                    row["diffuse_roughness"],
                    row["specular_roughness"],
                )
            )
    sheet = Image.new("RGB", (800, 360), "#181b21")
    draw = ImageDraw.Draw(sheet)
    names = ["Measured", *MODELS]
    colors = ["white", "#f6b26b", "#7accca", "#d6a4eb", "#83adff"]
    weights = np.array([0.2126, 0.7152, 0.0722])
    heights = [np.log1p(np.maximum(c @ weights, 0) / 0.01) for c in curves]
    peak = max(max(h) for h in heights)
    for i, (sphere, name, color, curve) in enumerate(
        zip(spheres, names, colors, heights)
    ):
        buf = np.zeros((160, 160, 3))
        pixels = np.zeros_like(normal)
        pixels[lit] = np.maximum(sphere, 0) * light[:, 2:3] * 3
        buf[mask] = pixels
        sheet.paste(Image.fromarray(srgb(buf)), (160 * i, 24))
        draw.text((160 * i + 4, 6), name, fill=color)
        points = [
            (45 + int(a * 8.5), 322 - int(110 * c / max(peak, 1e-12)))
            for a, c in zip(angles, curve)
        ]
        draw.line(points, fill=color, width=2)
    draw.text(
        (12, 190),
        f"{rows[0]['material']} | log(1+Y/0.01) | peak {peak:.2f}",
        fill="white",
    )
    draw.text(
        (45, 332),
        "0 deg                 incidence, opposite azimuth, view 40 deg                 85 deg",
        fill="white",
    )
    sheet.save(output / (rows[0]["material"] + ".png"))


def run(archive, output):
    with archive.open("rb") as f:
        if hashlib.file_digest(f, "md5").hexdigest() != ARCHIVE_MD5:
            raise ValueError("MERL archive checksum mismatch")
    light, view, held = grid()
    g = geometry(light, view)
    output.mkdir(exist_ok=True, parents=True)
    rows = []
    with ZipFile(archive) as z:
        paths = sorted(n for n in z.namelist() if n.endswith(".binary"))
        if len(paths) != 100:
            raise ValueError("expected 100 measured BRDFs")
        for path in paths:
            raw = z.read(path)
            if tuple(np.frombuffer(raw, "<i4", 3)) != (90, 90, 180):
                raise ValueError(path)
            table = np.frombuffer(raw, "<f8", offset=12).reshape(3, 90, 90, 180)
            name = Path(path).stem
            fitted = fit(name, g, lookup(table, light, view), held)
            rows.extend(fitted)
            if name in REPRESENTATIVES:
                charts(table, fitted, output)
    (output / "fits.json").write_text(json.dumps(rows, indent=2))
    with (output / "fits.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    report = {}
    for group, subset_rows in [
        ("all", rows),
        ("selected", [r for r in rows if r["material"] in REPRESENTATIVES]),
    ]:
        report[group] = {
            m: {
                k: float(np.median([r[k] for r in subset_rows if r["model"] == m]))
                for k in ("rmse", "log_rmse")
            }
            for m in MODELS
        }
    (output / "summary.json").write_text(json.dumps(report, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.archive, args.output)
