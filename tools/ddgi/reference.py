"""Double-precision CPU oracle for an unfiltered directional probe update."""

import numpy as np


def integrate(rays):
    directions = []
    for axis in range(3):
        for sign in (1, -1):
            for y in (-1, 0, 1):
                for x in (-1, 0, 1):
                    direction = [x, y]
                    direction.insert(axis, sign)
                    directions.append(direction)
    normal = np.array(directions) / np.linalg.norm(directions, axis=1, keepdims=True)
    cosine = np.maximum(0, normal @ rays[:, 0, :3].T)
    area = rays[:, 1, 3]
    weights = cosine * area
    weights /= weights.sum(axis=1, keepdims=True)
    distance_weights = cosine**24 * area
    distance_weights /= distance_weights.sum(axis=1, keepdims=True)
    distance = abs(rays[:, 0, 3])
    result = np.zeros((54, 2, 4))
    result[:, 0, :3] = weights @ rays[:, 1, :3]
    result[:, 1, 0] = distance_weights @ distance
    result[:, 1, 1] = distance_weights @ (distance**2)
    result[:, 1, 2] = area[rays[:, 0, 3] < 0].sum() <= 16
    return result


def verify_probe(directory):
    def read(name):
        return np.fromfile(directory / name, "<f4").astype(float).reshape(-1, 2, 4)

    expected = integrate(read("oracle-rays.bin"))
    actual = read("oracle-atlas.bin")
    np.testing.assert_allclose(actual, expected, rtol=1e-5, atol=1e-5)
    return float(abs(actual - expected).max())
