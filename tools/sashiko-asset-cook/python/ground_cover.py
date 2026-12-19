"""Cook five communities into two 3x2 ground-cover atlases.

All channels follow one cut, including across wrapped edges. Never resize a
whole atlas: adjacent tiles must remain isolated even at grazing angles.
"""
from pathlib import Path
import struct

import cv2
import numpy as np
from PIL import Image

from terrain_material import linear, srgb, unit, relief

SIDE, BORDER, LEVELS = 2048, 64, 7
CORE = SIDE - 2 * BORDER


def patch(folder, name, start, side=CORE):
    # Start at a repeatable crop. The final 128 pixels are an overlap
    # with the neighbouring period, discarded after compositing.
    x, y = start
    planes = []
    for key in ("diff", "nor_gl", "rough", "ao", "disp"):
        path = folder / f"{name}_{key}_4k.jpg"
        with Image.open(path) as im:
            if im.size != (4096, 4096):
                raise ValueError(f"incorrect scan size for {path}")
            region = im.crop((x, y, x + side + 128, y + side + 128))
            if side != CORE:
                region = region.resize((SIDE, SIDE), Image.Resampling.LANCZOS)
            p = np.asarray(region, np.float32) / 255.
            if key in ("diff", "nor_gl"):
                planes.append(linear(p) if key == "diff" else unit(2*p-1))
            else:
                planes.append(p if p.ndim == 2 else p[:, :, 0])
    planes[-1] = np.clip(.5 + .59 * relief(planes[-1]), .02, .98)
    return np.dstack(planes)


def noise(n, seed):
    # Periodic value field for patch transitions.
    x = np.arange(SIDE, dtype=np.float32) * (n / CORE)
    field = np.random.default_rng(seed).standard_normal((n, n)).astype(np.float32)
    return cv2.remap(field, *np.meshgrid(x, x), cv2.INTER_CUBIC, borderMode=cv2.BORDER_WRAP)


def overlay(a, b, weight):
    w = np.clip(.5+weight+1.8*(b[:, :, 8]-a[:, :, 8]), 0., 1.)
    a += (b-a)*(w*w*(3.-2.*w))[:, :, None]


def community(folder, k):
    if k == 0:
        a = patch(folder, "forrest_ground_01", (500, 400))
        overlay(a, patch(folder, "roots", (1100, 900)), noise(6, 7)*1.6-1.55)
        a[:, :, :3] *= [.60, .54, .46]
    elif k == 1:
        a = patch(folder, "leafy_grass", (840, 1400))
        a[:, :, :3] *= [.42, .72, .41]
    elif k == 2:
        a = patch(folder, "forrest_ground_01", (1990, 1870))
        a[:, :, :3] *= [.98, .67, .45]
        soil = patch(folder, "dry_ground_01", (900, 1100), 960)
        soil[:, :, :3] *= [.69, .55, .43]
        overlay(a, soil, noise(11, 8)*1.5-1.35)
    elif k == 3:
        a = patch(folder, "forest_leaves_02", (0, 800))
        # Moss has a higher green/red ratio than the intervening litter.
        moss = np.clip(4.*(a[:, :, 1]/(.01+a[:, :, 0])-.54), 0, 1)
        a[:, :, :3] *= np.array([.4, .43, .34]) + moss[:, :, None]*[-.09, .15, -.08]
    else:
        a = patch(folder, "forest_leaves_03", (450, 1000))
        root = patch(folder, "roots", (130, 350))
        root[:, :, :3] *= [.44, .46, .52]
        overlay(a, root, noise(9, 9)*1.3-1.9)
        a[:, :, :3] *= [1.14, .91, .83]
    for axis in (0, 1):
        p = np.swapaxes(a, 0, axis)
        ramp = np.linspace(0., 1., 128, dtype=np.float32)[:, None]
        height = p[:128, :, 8] - p[CORE:, :, 8]
        w = np.clip((ramp-.5)*5.+2.*height+.5, 0., 1.)
        p[:128] = p[CORE:] + (p[:128]-p[CORE:])*(w*w*(3.-2.*w))[:, :, None]
    return a[:CORE, :CORE].copy()


def atlases(out: Path, folder: Path):
    shapes = [(SIDE*2 >> i, SIDE*3 >> i, 4) for i in range(LEVELS)]
    color, reliefs = ([np.zeros(shape, np.uint8) for shape in shapes] for _ in range(2))
    for k in range(5):
        a = community(folder, k)
        for i in range(LEVELS):
            size, edge = SIDE >> i, BORDER >> i
            if i:
                n = CORE >> i
                a = cv2.resize(a, (n, n), interpolation=cv2.INTER_AREA)
            # Preserve subpixel normal variance as roughness.
            norm = a[:, :, 3:6]
            variance = np.maximum(0., 1.-np.linalg.norm(norm, axis=2))
            rough = np.sqrt(a[:, :, 6]**2 + variance)
            rgb = np.dstack((srgb(a[:, :, :3]), rough))
            packed = np.dstack((unit(norm)[:, :, :2]*.5+.5, a[:, :, 8], a[:, :, 7]))
            x, y = k % 3 * size, k // 3 * size
            for target, data in ((color, rgb), (reliefs, packed)):
                pixels = np.rint(np.clip(data, 0., 1.)*255.).astype(np.uint8)
                target[i][y:y+size, x:x+size] = np.pad(pixels, ((edge,edge),(edge,edge),(0,0)), mode="wrap")
    for name, levels in (("sward", color), ("sward_relief", reliefs)):
        with (out / (name+".rgba")).open("wb") as f:
            f.write(struct.pack("<III", SIDE*3, SIDE*2, LEVELS))
            for level in levels:
                level.tofile(f)
