"""Project the paired floor and Lucy surface measurements through the fixture camera."""

import numpy as np


def camera_receivers(scene, surface):
    width, height = 320, 240
    eye = np.array([0, 1.14, 3.6])
    forward = np.array([0, 0.98, 0]) - eye
    forward /= np.linalg.norm(forward)
    right = np.cross(forward, [0, 1, 0])
    right /= np.linalg.norm(right)
    up = np.cross(right, forward)
    depth = np.full((height, width), np.inf)
    uv_image = np.zeros((height, width, 2))
    owner = np.full((height, width), -1)
    positions = np.zeros((height, width, 3))
    normals = np.zeros_like(positions)
    diffuse = np.zeros_like(positions)
    emission = np.zeros_like(positions)
    for mi, mesh in enumerate(scene["meshes"]):
        tri = np.asarray(mesh["triangles"])
        delta = tri - eye
        z = delta @ forward
        xy = np.stack((delta @ right, -delta @ up), axis=-1) / z[:, :, None] * (width * 42 / 36) + [
            width / 2,
            height / 2,
        ]
        is_floor = np.max(abs(tri[:, :, 1])) < 1e-6
        uv = surface.uv if mi == surface.mesh else (tri[:, :, [0, 2]] * [1, -1] + 1) / 2
        for i, polygon in enumerate(xy):
            lo = np.maximum(0, np.ceil(polygon.min(axis=0) - 0.5).astype(int))
            hi = np.minimum(
                [width - 1, height - 1], np.floor(polygon.max(axis=0) - 0.5).astype(int)
            )
            if np.any(hi < lo):
                continue
            a, b = polygon[1:] - polygon[0]
            det = np.cross(a, b)
            if abs(det) < 1e-9:
                continue
            y, x = np.mgrid[lo[1] : hi[1] + 1, lo[0] : hi[0] + 1]
            p = np.stack((x + 0.5, y + 0.5), axis=-1) - polygon[0]
            u, v = np.cross(p, b) / det, np.cross(a, p) / det
            bary = np.stack((1 - u - v, u, v), axis=-1)
            weighted = bary / z[i]
            distance = 1 / weighted.sum(axis=-1)
            keep = (bary.min(axis=-1) >= 0) & (distance < depth[y, x])
            y, x = y[keep], x[keep]
            depth[y, x] = distance[keep]
            owner[y, x] = 0 if is_floor else 1 if mi == surface.mesh else -1
            weights = weighted[keep] * distance[keep, None]
            uv_image[y, x] = weights @ uv[i]
            positions[y, x] = weights @ tri[i]
            normal = np.cross(tri[i, 1] - tri[i, 0], tri[i, 2] - tri[i, 0])
            normals[y, x] = normal / np.linalg.norm(normal)
            diffuse[y, x], emission[y, x] = mesh["diffuse"], mesh["emission"]
    mask = np.isfinite(depth)
    return dict(
        mask=mask,
        positions=positions[mask],
        normals=normals[mask],
        diffuse=diffuse[mask],
        emission=emission[mask],
        owner=owner,
        uv=uv_image,
    )


def camera_images(
    camera, samples, floor, floor_ref, atlas, reference, surface, directory, save_image
):
    mask = camera["mask"]
    height, width = mask.shape
    indirect, full = samples[:, 0], samples[:, 1]

    def lit_image(irradiance, include_emitter):
        image = np.zeros((height, width, 3))
        image[mask] = camera["diffuse"] * irradiance + (
            camera["emission"] if include_emitter else 0
        )
        return image

    # Keep unit exposure for the three material-shaded views.
    save_image(
        directory / "camera-lighting.png",
        np.concatenate(
            (
                lit_image(np.maximum(0, full - indirect), True),
                lit_image(full, True),
                lit_image(indirect, False),
            ),
            axis=1,
        ),
    )
    owner, uv_image = camera["owner"], camera["uv"]
    result = np.zeros((height, width, 3))
    truth = np.zeros_like(result)
    for material, values, ref in [(0, floor, floor_ref), (1, atlas, reference[:, :, :3])]:
        y, x = np.nonzero(owner == material)
        h, w = values.shape[:2]
        column, row = np.clip((uv_image[y, x] * [w, h]).astype(int), [0, 0], [w - 1, h - 1]).T
        if material == 1:
            valid = surface.mask[row, column]
            y, x, row, column = y[valid], x[valid], row[valid], column[valid]
        result[y, x], truth[y, x] = values[row, column], ref[row, column]
    save_image(
        directory / "camera-comparison.png",
        np.concatenate((truth, result, 4 * abs(result - truth)), axis=1),
    )
