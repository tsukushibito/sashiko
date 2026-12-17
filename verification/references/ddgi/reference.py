"""Float64 reference for the first RTXGI-DDGI v1.3.7 probe update."""

import numpy as np


def rotation(frame, seed):
    def hash32(i):
        i = ((i ^ (i >> 16)) * 0x7feb352d) & 0xffffffff
        i = ((i ^ (i >> 15)) * 0x846ca68b) & 0xffffffff
        return i ^ (i >> 16)

    key = hash32(frame ^ hash32(seed))
    u, a, b = [(hash32((key + i) & 0xffffffff) >> 8) / 2**24 for i in range(3)]
    a, b = 2*np.pi*a, 2*np.pi*b
    return np.array([np.sqrt(1-u)*np.sin(a), np.sqrt(1-u)*np.cos(a),
                     np.sqrt(u)*np.sin(b), np.sqrt(u)*np.cos(b)])


def verify_directions(rays, frame, seed):
    for fixed, count in [(True, 32), (False, 224)]:
        i = np.arange(count)
        z = 1 - (2*i+1)/count
        angle = np.pi*(np.sqrt(5)-1)*i
        r = np.sqrt(1-z*z)
        expected = np.stack([r*np.cos(angle), r*np.sin(angle), z], axis=1)
        if not fixed:
            q = rotation(frame, seed)
            expected += 2*np.cross(q[:3], np.cross(q[:3], expected)-q[3]*expected)
        np.testing.assert_allclose((rays[:32] if fixed else rays[32:])[:, 0, :3],
                                   expected, atol=7e-5)


def directions(size):
    y, x = np.indices((size, size))
    uv = (np.stack([x, y], axis=-1) + 0.5) * (2 / size) - 1
    z = 1 - np.abs(uv).sum(axis=-1)
    xy = np.where(z[..., None] >= 0, uv, (1 - abs(uv[..., ::-1])) * np.where(uv < 0, -1, 1))
    n = np.dstack([xy, z]).reshape(-1, 3)
    return n / np.linalg.norm(n, axis=1, keepdims=True)


def bordered(interior):
    size = int(np.sqrt(len(interior)))
    tile = np.pad(interior.reshape(size, size, -1), ((1, 1), (1, 1), (0, 0)), mode="edge")
    for edge in [0, -1]:
        tile[edge, 1:-1] = tile[edge, -2:0:-1].copy()
        tile[1:-1, edge] = tile[-2:0:-1, edge].copy()
        for other in [0, -1]:
            tile[edge, other] = tile[-2 if edge == 0 else 1, -2 if other == 0 else 1]
    return tile.reshape(-1, tile.shape[-1])


def integrate(rays, spacing):
    fixed, lighting = rays[:32], rays[32:]
    radiance = lighting[:, 1, :3]
    weight = lighting[:, 1, 3]
    hit = lighting[:, 0, 3]
    result = np.zeros((321, 4))
    result[:320, 3] = 1
    for size in (6, 14):
        cosine = np.maximum(0, directions(size) @ lighting[:, 0, :3].T)
        if size == 6:
            if (hit < 0).sum() >= int(len(hit) * 0.1):
                continue
            weights = cosine * weight * (hit >= 0)
            samples = radiance
        else:
            weights = cosine**50 * weight
            t = np.minimum(abs(hit), 1.5 * np.linalg.norm(spacing))
            samples = np.stack([t, t*t], axis=-1)
        norm = np.maximum(weights.sum(axis=1, keepdims=True), len(hit) * 1e-9)
        mean = (weights @ samples) / (2 * norm)
        if size == 6:
            encoded = mean ** 0.2
            encoded[encoded @ [0.2126, 0.7152, 0.0722] > 0.1] *= 0.25
            result[:64, :3] = bordered(encoded)
        else:
            result[64:320, :2] = bordered(mean)
    paths = fixed[:, 0]
    back = paths[:, 3] < 0
    inside = back.mean() > 16383 / 65535
    nearby = np.all(abs(paths[:, :3]) * paths[:, 3:] <= spacing, axis=1)
    result[-1, 3] = 1 if not inside and np.any(nearby & ~back) else -1
    return result


def verify_probe(directory, seed):
    from mathutils.bvhtree import BVHTree

    volume = np.fromstring((directory / "volume.txt").read_text(), sep=" ")
    counts = volume[6:9].astype(int)
    extent = volume[3:6] - volume[:3]
    bias = 0.1 * (extent / counts).min()
    spacing = (extent - 2 * bias) / (counts - 1)
    probe = min(219, counts.prod() - 1)
    position = volume[:3] + bias + spacing * np.unravel_index(probe, counts, order="F")
    actual = np.fromfile(directory / "oracle-atlas.bin", "<f4").reshape(321, 4)
    radius = np.linalg.norm(actual[-1, :3] / spacing)
    if not np.isfinite(radius) or radius > 0.45:
        raise ValueError("probe escaped its placement ellipsoid")
    position += actual[-1, :3]
    first_lighting = (directory / "lights.txt").read_text().splitlines()[0]
    lights = np.fromstring(first_lighting, sep=" ")[3:].reshape(-1, 4, 3)
    vertices = np.fromfile(directory / "triangles.bin", "<f4").reshape(-1, 3)
    triangles = np.arange(len(vertices)).reshape(-1, 3)
    bvh = BVHTree.FromPolygons(vertices.tolist(), triangles.tolist(), all_triangles=True)
    rays = np.fromfile(directory / "oracle-rays.bin", "<f4").reshape(256, 2, 4).astype(float)
    verify_directions(rays, 0, seed)
    epsilon = bias * 0.004
    far = volume[9] if len(volume) > 9 else 2 * extent.max()
    for i, (x, y, z, signed) in enumerate(rays[:32, 0]):
        polar = 1 - (2*i+1)/32
        radius = np.sqrt(1-polar*polar)
        angle = (np.sqrt(5)-1)*np.pi*i
        direction = np.array([x, y, z])
        np.testing.assert_allclose(direction, [radius*np.cos(angle),radius*np.sin(angle),polar], atol=2e-5)
        _, normal, hit, distance = bvh.ray_cast(position + epsilon*direction, direction, far-epsilon)
        closest = far if hit is None else distance + epsilon
        expected = 1e27 if hit is None else closest * (-0.2 if direction @ normal > 0 else 1)
        for center, u, v, _ in lights:
            n = np.cross(u, v)
            denom = n @ direction
            if abs(denom) < 1e-12:
                continue
            t = n @ (center - position) / denom
            q = position + t * direction - center
            if epsilon < t < closest and abs(q @ u) <= u @ u and abs(q @ v) <= v @ v:
                closest = expected = t
        np.testing.assert_allclose(signed, expected, atol=1e-4, rtol=1e-5)
    expected = integrate(rays, spacing)
    # The earlier placement pass owns xyz. Its origin was checked against the BVH rays above.
    np.testing.assert_equal(actual[-1, 3], expected[-1, 3])
    np.testing.assert_allclose(actual[:-1], expected[:-1], rtol=1e-5, atol=1e-5)
    return float(abs(actual[:-1] - expected[:-1]).max())
