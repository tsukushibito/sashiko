"""FP64 direct reflectance references; angles are outward, values in sr^-1."""

from functools import lru_cache
from pathlib import Path
import re

import numpy as np

MODELS = ("lambert", "burley2012", "chan2018", "eon")


def geometry(light, view):
    light, view = np.broadcast_arrays(light, view)
    half = light + view
    half = half / np.linalg.norm(half, axis=-1, keepdims=True)
    return tuple(
        np.clip(x, 0, 1)
        for x in (
            light[..., 2:3],
            view[..., 2:3],
            half[..., 2:3],
            np.sum(half * view, axis=-1, keepdims=True),
        )
    )


def specular(g, f0, rough):
    nl, nv, nh, vh = g
    a2 = max(rough * rough, 0.001) ** 2
    density = a2 / np.maximum(np.pi * (nh * nh * (a2 - 1) + 1) ** 2, 1e-12)
    shadow = nv * np.sqrt(nl * nl * (1 - a2) + a2) + nl * np.sqrt(
        nv * nv * (1 - a2) + a2
    )
    return density * 0.5 / np.maximum(shadow, 1e-6) * (f0 + (1 - f0) * (1 - vh) ** 5)


@lru_cache(maxsize=1)
def balance_table():
    path = (
        Path(__file__).resolve().parents[2]
        / "crates/sashiko-renderer/shaders/lighting/eon_balance.hlsli"
    )
    words = np.array(
        [int(s, 16) for s in re.findall(r"0x[0-9a-f]+", path.read_text())], "<u4"
    )
    size = int(np.sqrt(words.size))
    return words.view("<f2").astype(float).reshape(size, size, 2)


def eon_factor(mu, specular_roughness, rough):
    table = balance_table()
    scale = len(table) - 1
    x = np.sqrt(mu) * scale
    y = specular_roughness * scale
    i = np.minimum(x.astype(int), scale - 1)
    j = min(int(y), scale - 1)
    endpoints = table[j] + (y - j) * (table[j + 1] - table[j])
    factors = endpoints[:, 0] + rough * (endpoints[:, 1] - endpoints[:, 0])
    return factors[i] + (x - i) * (factors[i + 1] - factors[i])


def diffuse(model, g, albedo, f0, rough, specular_roughness=None):
    nl, nv, nh, vh = g
    macro = (1 - f0) * (1 - (1 - vh) ** 5)
    if model == "lambert":
        return macro * albedo / np.pi
    if model == "burley2012":
        edge = 2 * rough * vh**2 - 0.5
        return (
            albedo
            / np.pi
            * (1 - f0)
            * (1 + edge * (1 - nl) ** 5)
            * (1 + edge * (1 - nv) ** 5)
        )
    if model == "chan2018":
        g_fit = np.clip(np.log2(2 / max(rough**4, 1e-8) - 1) / 18, 0, 1)
        blend = np.clip(2.2 * g_fit - 0.5, 0, 1)
        smooth = (1 - 0.75 * (1 - nl) ** 5) * (1 - 0.75 * (1 - nv) ** 5)
        base = (1 - blend) * (vh + (1 - vh) ** 5) + blend * smooth
        retro = (
            (34.5 * g_fit**2 - 59 * g_fit + 24.5)
            * vh
            * 2 ** (-max(73.2 * g_fit - 21.2, 8.9) * np.sqrt(nh))
        )
        return albedo * (1 - f0) / 0.96 * np.minimum(1, (base + retro) / np.pi)
    if model != "eon":
        raise ValueError(model)
    r = 0.4 * rough
    rho = albedo * (1 + 0.189468 * (1 - albedo) * r)
    a = (1 - r) + r / (1.5 - 2 / (3 * np.pi))
    s = 2 * vh**2 - 1 - nl * nv
    directional = a * (
        1 + r * np.where(s > 0, s / np.maximum(np.maximum(nl, nv), 1e-6), s)
    )
    multi = 1 - a * (1 + r * 0.262048 * (1 - 0.5 * (nl + nv)))
    spec = rough if specular_roughness is None else specular_roughness
    layer = eon_factor(nl, spec, rough) * eon_factor(nv, spec, rough)
    return ((1 - f0) / 0.96) * layer * rho * (directional + rho * multi) / np.pi


def vector(theta, phi):
    return np.stack(
        np.broadcast_arrays(
            np.sin(theta) * np.cos(phi), np.sin(theta) * np.sin(phi), np.cos(theta)
        ),
        axis=-1,
    )
