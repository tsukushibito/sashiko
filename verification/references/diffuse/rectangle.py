"""Measure the rectangle diffuse quadrature against an independent area integral."""

import json
from pathlib import Path
import sys

import numpy as np

from reference import MODELS, diffuse, geometry, vector


def patch_weights(points):
    directions = points / np.linalg.norm(points, axis=-1, keepdims=True)
    nxt = np.roll(directions, -1, axis=1)
    axis = np.cross(directions, nxt)
    length = np.linalg.norm(axis, axis=-1)
    angle = np.arctan2(length, np.sum(directions * nxt, axis=-1))
    return abs(np.sum(axis[:, :, 2] * angle / length, axis=1)) / 2


def evaluate(offset, distance, rough, model):
    center = np.array([offset, 0, distance])
    view = vector(np.radians(65), np.pi)

    def response(points):
        return diffuse(
            model,
            geometry(points / np.linalg.norm(points, axis=-1, keepdims=True), view),
            np.array([0.18, 0.5, 0.82]),
            0.04,
            rough,
        )

    # Unit half-width, half-height 0.6; cosine at the light and surface each equals d/r.
    q, w = np.polynomial.legendre.leggauss(112)
    x, y = np.meshgrid(q, 0.6 * q)
    p = center + np.stack((x.ravel(), y.ravel(), np.zeros(x.size)), axis=-1)
    weights = (
        (0.6 * w[:, None] * w[None, :]).ravel()
        * distance**2
        / np.sum(p * p, axis=1) ** 2
    )
    exact = weights @ response(p)
    errors = {}
    for count in (2, 4, 8, 16):
        uv = (np.arange(count) + 0.5) * 2 / count - 1
        x, y = np.meshgrid(uv, 0.6 * uv)
        patches = center + np.stack((x.ravel(), y.ravel(), np.zeros(x.size)), axis=-1)
        corners = (
            np.array([[-1, -0.6, 0], [1, -0.6, 0], [1, 0.6, 0], [-1, 0.6, 0]]) / count
        )
        result = patch_weights(patches[:, None, :] + corners) @ response(patches)
        errors[count] = float(np.max(abs(result / exact - 1)))
    return errors


if __name__ == "__main__":
    result = {}
    for model in MODELS[1:]:
        for x, z in [(0, 0.4), (0.8, 0.7), (1.5, 2.0)]:
            for rough in (0.3, 1.0):
                result[f"{model}-{x}-{z}-{rough}"] = evaluate(x, z, rough, model)
    Path(sys.argv[1]).write_text(json.dumps(result, indent=2))
