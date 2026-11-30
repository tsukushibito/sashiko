"""Encode a latitude-longitude HDR panorama as an equal-area RGBA16F map."""
import cv2
import numpy as np


def equal_area(source, output, size, scale):
    grid = (np.arange(size, dtype=np.float32) + 0.5) * (2 / size) - 1
    with output.open("wb") as stream:
        for start in range(0, size, 128):
            x, y = np.meshgrid(grid, grid[start:start + 128])
            diagonal = 1 - abs(x) - abs(y)
            r = 1 - abs(diagonal)
            phi = np.pi / 4 * ((abs(y) - abs(x)) / np.maximum(r, 1e-10) + 1)
            radial = r * np.sqrt(2 - r * r)
            dx = np.copysign(radial * np.cos(phi), x)
            dy = np.copysign(radial * np.sin(phi), y)
            dz = np.copysign(1 - r * r, diagonal)
            u = (0.5 + np.arctan2(dz, dx) / (2 * np.pi)) * source.shape[1] - 0.5
            v = np.arccos(np.clip(dy, -1, 1)) * (source.shape[0] / np.pi) - 0.5
            rgb = cv2.remap(source, u, v.clip(0, source.shape[0]-1), cv2.INTER_LINEAR,
                            borderMode=cv2.BORDER_WRAP)[:, :, ::-1]
            rgba = np.ones((*x.shape, 4), dtype="<f2")
            rgba[:, :, :3] = rgb / scale
            rgba.tofile(stream)
    return dict(width=size, height=size, mip_levels=1, data=output.name, scale=scale)
