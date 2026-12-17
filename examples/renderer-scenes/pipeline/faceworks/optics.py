"""Preintegrate skin response and project lid coverage in the resting head."""
import cv2
import numpy as np


def diffusion_table(size=256):
    """Integrate clamped cosine on a cylinder and a penumbra across a step.

    Horizontal axis is incident cosine (-1..1) or visibility (0..1).
    Vertical axis is sigma / local radius (0..1.5) or blur strength (0..1).
    Each colour channel is a normalized mixture of narrow and broad Gaussians.
    """
    z = np.linspace(-4, 4, 81)
    weights = np.exp(-.5 * z**2)
    weights /= weights.sum()
    radius = np.linspace(0, 1.5, size//2)[:, None]
    u = np.linspace(0, 1, size)
    theta = np.arccos(2 * u - 1)
    table = np.ones((size, size, 4))
    for channel, (width, broad) in enumerate(((1., .42), (.42, .32), (.22, .24))):
        response = np.zeros((size//2, size))
        for scale, fraction in ((width, broad), (.11, 1 - broad)):
            for distance, mass in zip(z, weights):
                angle = radius * distance * scale
                response += np.maximum(np.cos(theta + angle), 0) * mass * fraction
        table[:size//2, :, channel] = response
        # Re-map the PCF edge into a narrower core and a colour-dependent tail.
        strength = radius / 1.5
        slope = 3.4 / np.sqrt(1 + (strength * width * 4.2)**2)
        left, right = u ** slope, (1 - u) ** slope
        table[size//2:, :, channel] = left / (left + right)
    return np.rint(table.clip(0, 1) * 255).astype("uint8")


def lid_contact(head, pivot, size=256):
    """Distance to the projected eyelids. Coordinates are independent of eye UVs."""
    vertices, triangles = head
    local = vertices[:, :3] - pivot
    # The 35 mm square covers the full eyeball. Cull triangles behind its centre.
    coords = np.rint((local[:, :2] * [1, -1] / .035 + .5) * size).astype("int32")
    polygons = coords[triangles]
    keep = ((local[triangles, 2].min(axis=1) > 0)
            & (polygons.max(axis=1) >= 0).all(axis=1)
            & (polygons.min(axis=1) <= size).all(axis=1))
    free = np.full((size, size), 255, "uint8")
    for polygon in polygons[keep]:
        cv2.fillConvexPoly(free, polygon, 0)
    distance = cv2.distanceTransform(free, cv2.DIST_L2, 5) * .035 / size
    result = np.full((size, size, 4), 255, "uint8")
    result[:, :, 0] = np.rint(255 * (1 - np.exp(-distance / .0018))).astype("uint8")
    return result
