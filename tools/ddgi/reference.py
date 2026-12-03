"""Double-precision CPU oracle for an unfiltered directional probe update."""

import numpy as np


def bin_directions():
    directions = []
    for axis in range(3):
        for sign in (1, -1):
            for y in (-1, 0, 1):
                for x in (-1, 0, 1):
                    direction = [x, y]
                    direction.insert(axis, sign)
                    directions.append(direction)
    return np.array(directions) / np.linalg.norm(directions, axis=1, keepdims=True)


def integrate(rays, visibility_limits=None):
    normal = bin_directions()
    cosine = np.maximum(0, normal @ rays[:, 0, :3].T)
    area = rays[:, 1, 3]
    weights = cosine * area
    weights /= weights.sum(axis=1, keepdims=True)
    distance_weights = cosine**24 * area
    distance_weights /= distance_weights.sum(axis=1, keepdims=True)
    distance = abs(rays[:, 0, 3])
    result = np.zeros((54, 2, 4))
    result[:, 0, :3] = weights @ rays[:, 1, :3]
    if visibility_limits is not None:
        distance = np.minimum(distance, visibility_limits[:, None])
        result[:, 0, 3] = visibility_limits
    result[:, 1, 0] = (distance_weights * distance).sum(axis=1)
    result[:, 1, 1] = (distance_weights * distance**2).sum(axis=1)
    result[:, 1, 2] = area[rays[:, 0, 3] < 0].sum() <= 16
    return result


def verify_probe(directory):
    def read(name):
        return np.fromfile(directory / name, "<f4").astype(float).reshape(-1, 2, 4)

    # Intersect the fixture independently at the probe selected by lucy_ddgi.
    from mathutils.bvhtree import BVHTree

    volume = np.fromstring((directory / "volume.txt").read_text(), sep=" ")
    extent = volume[3:6] - volume[:3]
    counts = volume[6:9].astype(int)
    far = volume[9] if len(volume) > 9 else 2 * extent.max()
    bias = 0.1 * (extent / counts).min()
    spacing = (extent - 2 * bias) / (counts - 1)
    probe = min(219, counts.prod() - 1)
    cell = np.unravel_index(probe, counts, order="F")
    position = volume[:3] + bias + spacing * cell
    vertices = np.fromfile(directory / "triangles.bin", "<f4").reshape(-1, 3)
    triangles = np.arange(len(vertices)).reshape(-1, 3)
    bvh = BVHTree.FromPolygons(vertices.tolist(), triangles.tolist(), all_triangles=True)
    limits = []
    epsilon = bias * 0.004
    for direction in bin_directions():
        end = min(far, 1 / np.max(abs(direction) / spacing))
        hit = bvh.ray_cast(position + epsilon * direction, direction, end - epsilon)
        limits.append(far if hit[2] is None else epsilon + hit[3])
    expected = integrate(read("oracle-rays.bin"), np.array(limits))
    actual = read("oracle-atlas.bin")
    np.testing.assert_allclose(actual, expected, rtol=1e-5, atol=1e-5)
    return float(abs(actual - expected).max())
