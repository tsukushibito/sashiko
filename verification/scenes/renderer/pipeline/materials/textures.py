"""Deterministic studio illumination and material inputs for the sample scene."""

import numpy as np
from PIL import Image

TAU = 2 * np.pi


def maps(root):
    size = 512
    axis = (np.arange(size) + 0.5) / size
    u, v = np.meshgrid(axis, axis)
    rng = np.random.default_rng(303)

    def texture(name, *channels):
        colors = np.stack(np.broadcast_arrays(*channels), axis=-1)
        rgba = np.rint(255 * np.clip(colors, 0, 1)).astype("u1")
        Image.fromarray(rgba).save(root / (name + ".png"))

    def mask(name, value):
        texture(name, value, value, value)

    def noise(lattice):
        # Periodic gradient-free noise with smooth interpolation.
        field = rng.standard_normal((lattice, lattice))
        x = (u * lattice).astype(int)
        y = (v * lattice).astype(int)
        a, b = u * lattice - x, v * lattice - y
        a, b = a * a * (3 - 2 * a), b * b * (3 - 2 * b)
        right, up = (x + 1) % lattice, (y + 1) % lattice
        return (1 - b) * ((1 - a) * field[y, x] + a * field[y, right]) + b * (
            (1 - a) * field[up, x] + a * field[up, right]
        )

    def normal(name, height, intensity):
        x = intensity * (np.roll(height, 1, 1) - np.roll(height, -1, 1))
        y = intensity * (np.roll(height, 1, 0) - np.roll(height, -1, 0))
        inv = 0.5 / np.sqrt(1 + x * x + y * y)
        texture(name, 0.5 + x * inv, 0.5 + y * inv, 0.5 + inv)

    micro, grit, rock, hills = (noise(n) for n in (196, 96, 31, 9))
    surface = rock + grit * 0.40 + micro * 0.21
    normal("dents", surface, 0.68)
    texture("hammered", 0.95 + surface * 0.04, 0.29 + grit * 0.062, 1.0)
    normal("pits", micro, 0.59)
    mask("chips", 0.5 + 8 * (surface + 0.55 * hills - 0.86))

    # A satin weave with orthogonal threads alternating at crossings.
    warp, weft = np.cos(u * TAU * 64), np.cos(v * TAU * 128)
    checker = np.sin(u * TAU * 32) * np.sin(v * TAU * 64)
    thread = np.where(checker > 0, warp, weft)
    normal("warp", thread, 0.64)
    mask("weave", 0.9 + thread * 0.086 + micro * 0.035)

    # Only the outer clearcoat has drops. The substrate stays smooth.
    beads = np.zeros_like(u)
    for x, y, radius in rng.uniform([0, 0, 0.002], [1, 1, 0.024], size=(462, 3)):
        radius *= 0.86
        d = (u - x) ** 2 * 3.5 + (v - y) ** 2
        beads += np.sqrt(np.maximum(radius**2 - d, 0))
    normal("beads", beads, 245)

    talus = rock * 0.52 + hills + grit * 0.31 + micro * 0.24
    normal("stone", talus, 1.9)
    grit_color = 0.55 + 0.086 * talus + 0.045 * micro
    texture("soil", 1.11 * grit_color, 0.88 * grit_color, 0.62 * grit_color)
    mask("hollows", 0.77 + talus * 0.2)

    # One coverage image feeds camera depth, VSM/CSM and the opaque pass.
    x = (u - 0.5) * 2
    taper = np.sin(v * np.pi) ** 0.76
    width = taper * (0.88 + 0.04 * np.cos(TAU * 17 * v))
    veins = np.exp(-140 * np.abs(x)) + 0.6 * np.exp(
        -6 * np.abs(np.sin(TAU * (v * 7 - np.abs(x) * 1.7)))
    )
    intensity = 0.55 + 0.27 * veins + 0.15 * v + 0.03 * rock
    texture("leaf", intensity * (0.44 + v * 0.33), intensity, intensity * 0.27, np.abs(x) < width)
    mask("veins", 0.86 + 0.14 * v - veins * 0.26)


def studio(root):
    # Equal-solid-angle square map expected by the scene cooker. Large
    # softboxes show the spread and color of each specular lobe.
    n = 96
    u, v = np.meshgrid((np.arange(n) + 0.5) * 2 / n - 1, (np.arange(n) + 0.5) * 2 / n - 1)
    diagonal = 1 - np.abs(u) - np.abs(v)
    r = 1 - np.abs(diagonal)
    phi = np.pi / 4 * ((np.abs(v) - np.abs(u)) / r + 1)
    radial = r * np.sqrt(2 - r * r)
    x = np.copysign(radial * np.cos(phi), u)
    y = np.copysign(radial * np.sin(phi), v)
    z = np.copysign(1 - r * r, diagonal)
    rgba = np.ones((n, n, 4))
    color = rgba[:, :, :3]
    color[:] = (0.07 + 0.17 * y.clip(0, 1) ** 2)[:, :, None] * np.array([0.82, 0.90, 1.0])
    color[(x < -0.42) & (y > 0.28) & (z > 0.38)] = [4.5, 4.0, 3.2]
    color[(x > 0.70) & (y > -0.05) & (np.abs(z - 0.26) < 0.16)] = [2.2, 3.0, 4.6]
    color[(z < -0.38) & (y > 0.57)] = [3.0, 3.7, 4.3]
    (root / "studio.hdr16").write_bytes(rgba.astype("<f2").tobytes())
    return {"width": n, "height": n, "mip_levels": 1, "data": "studio.hdr16"}
