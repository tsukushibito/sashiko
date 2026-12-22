"""Cook two aligned ground scans into five RGBA8 mip chains.

Each scan supplies sRGB diffuse, tangent-space +Y normal, linear perceptual
roughness, ambient visibility and displacement. Use the same UV chart for
all five outputs. RGB of *_n and all four channels of relief are linear.
"""
from dataclasses import dataclass
from pathlib import Path
import struct

import cv2
import numpy as np
from PIL import Image


@dataclass(frozen=True)
class Scan:
    diffuse: Path
    normal: Path
    roughness: Path
    visibility: Path
    height: Path


def linear(srgb):
    return np.where(srgb <= .04045, srgb / 12.92, ((srgb + .055) / 1.055) ** 2.4)


def srgb(rgb):
    return np.where(rgb <= .0031308, rgb * 12.92, 1.055 * rgb ** (1 / 2.4) - .055)


def unit(normals):
    length = np.linalg.norm(normals, axis=2, keepdims=True)
    return np.divide(normals, length, out=np.full_like(normals, [0, 0, 1]), where=length > 1e-6)


def write_chain(path, data, encode):
    """Filter the linear signal, never the quantized or unitized mip."""
    n = data.shape[0]
    with path.open("wb") as out:
        out.write(struct.pack("<III", n, n, n.bit_length()))
        while True:
            values = encode(data)
            rgba = np.full((n, n, 4), 255, np.uint8)
            rgba[:, :, :values.shape[2]] = np.rint(np.clip(values, 0, 1) * 255)
            out.write(rgba.tobytes())
            if n == 1:
                break
            n //= 2
            data = cv2.resize(data, (n, n), interpolation=cv2.INTER_AREA)


def grain_detail(data):
    """Remove broad bands from a repeating scan, retaining its channel means."""
    # Two centred box passes form a triangular low pass. At 2048 texels
    # per 80 cm, each window spans about 5 cm. Wrap both passes so a
    # feature crossing a tile edge gets the same treatment on either side.
    radius = data.shape[0] // 32
    if not radius:
        return data
    border = 2 * radius
    size = (2 * radius + 1,) * 2
    pad = np.pad(data, ((border, border), (border, border), (0, 0)), mode="wrap")
    low = cv2.blur(cv2.blur(pad, size), size)[border:-border, border:-border]
    mean = data.mean(axis=(0, 1), dtype=np.float64).astype(data.dtype)
    return data - low + mean


def write_color(path, rgb, *, grain=True):
    color = linear(rgb)
    if grain:
        color = np.clip(grain_detail(color), 0., 1.)
    write_chain(path, color, srgb)


def write_normal(path, rgb, *, scale=1., grain=True):
    normal = rgb * 2 - 1
    normal[:, :, :2] *= scale
    normal = unit(normal)
    if grain:
        normal[:, :, :2] = grain_detail(normal[:, :, :2])
        normal = unit(normal)
    write_chain(path, normal, lambda v: unit(v) * .5 + .5)


def relief(height):
    # Remove broad undulations from the scan before comparing grains. The
    # displacement ranges and reference planes of two scans are unrelated.
    r = max(1, height.shape[0] // 40)
    padded = np.pad(height, r, mode="wrap")
    local = height - cv2.blur(padded, (2 * r + 1,) * 2)[r:-r, r:-r]
    span = np.percentile(local, 95) - np.percentile(local, 5)
    return np.clip(local / max(span, 1 / 255), -1, 1)


def ground_pair(out, soil, gravel, side):
    """Write soil, gravel, their *_n maps and shared RGBA relief.

    R/G are the measured roughness of soil/gravel. B stores visibility
    including the small crevices that wet first. A selects grains standing
    above the fines, at a material coverage of 50%.
    """
    if side <= 0 or side & (side - 1):
        raise ValueError("ground maps must have a power-of-two side")

    def read(path, mode="L"):
        with Image.open(path) as image:
            if image.size != (side, side):
                raise ValueError(f"unaligned ground map: {path}")
            return np.asarray(image.convert(mode), dtype=np.float32) / 255

    for name, scan in [("soil", soil), ("gravel", gravel)]:
        write_color(out / f"{name}.rgba", read(scan.diffuse, "RGB"))
        write_normal(out / f"{name}_n.rgba", read(scan.normal, "RGB"))

    combine(out, *((read(m.height), read(m.visibility),read(m.roughness)) for m in (soil,gravel)))


def combine(out,soil,gravel,scales=(1.,1.)):
    a, b = relief(soil[0])*scales[0], relief(gravel[0])*scales[1]
    t = np.clip(.35 + 2.8 * (b - .55 * a), 0, 1)
    mask = t * t * (3 - 2 * t)
    visibility = (1 - mask) * soil[1] + mask * gravel[1]
    crown = np.clip(.55 + a * (1 - mask) + b * mask, 0, 1)
    packed = np.stack((soil[2], gravel[2],
                       .72 * visibility + .28 * crown, mask), axis=2)
    # Filter the two roughnesses and visibility together, preserving
    # the height-based grain selection in alpha and the wetting response.
    packed[:, :, :3] = np.clip(grain_detail(packed[:, :, :3]), 0., 1.)
    write_chain(out / "relief.rgba", packed, lambda v: v)
