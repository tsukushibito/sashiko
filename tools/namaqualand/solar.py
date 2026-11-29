"""Build the two Rogland skies and integrate the directional sun in scene units."""
import argparse
import json
from pathlib import Path

import cv2
import numpy as np


LUMA = np.array([0.2126, 0.7152, 0.0722])
# The Rogland disc spans about 0.53 degrees, plus a one-pixel optical edge.
DISC_RADIUS = 0.32
RING_OUTER_RADIUS = 0.45


def directions(x, y, width, height):
    azimuth = ((x + 0.5) / width - 0.5) * (2 * np.pi)
    zenith = (y + 0.5) / height * np.pi
    return np.stack([np.sin(zenith) * np.cos(azimuth), np.cos(zenith),
                     np.sin(zenith) * np.sin(azimuth)], axis=-1)


def split_sun(source):
    """Fit the local sky under the solar disc and integrate only the removed RGB."""
    h, w = source.shape[:2]
    # Input is OpenCV BGR. All photometric calculations below use linear RGB.
    y0, x0 = np.unravel_index(cv2.transform(source, LUMA[::-1].reshape(1, 3)).argmax(), (h, w))
    pitch = np.sin((y0 + 0.5) * np.pi / h)
    half_y = int(np.ceil(RING_OUTER_RADIUS * h / 180)) + 5
    half_x = int(np.ceil(RING_OUTER_RADIUS * w / (360 * pitch))) + 5
    yy, xx = np.mgrid[max(0, y0-half_y):min(h, y0+half_y+1), x0-half_x:x0+half_x+1]
    xx %= w
    ray = directions(xx, yy, w, h)
    rgb = source[yy, xx, ::-1].astype('float64')
    luminance = rgb @ LUMA
    core = (luminance > 0.1 * luminance.max()) & (ray @ directions(x0, y0, w, h) > np.cos(np.radians(0.6)))
    center = (luminance[core] @ ray[core])
    center /= np.linalg.norm(center)
    cos_angle = ray @ center
    disc = cos_angle >= np.cos(np.radians(DISC_RADIUS))
    ring = (~disc) & (cos_angle >= np.cos(np.radians(RING_OUTER_RADIUS)))
    if ring.sum() < 3 or not disc.any():
        raise ValueError("The source must resolve the Rogland solar disc and surrounding sky")
    # A sloping RGB background preserves the nearby sky gradient.
    dx = (xx - x0 + w//2) % w - w//2
    plane = np.stack([np.ones_like(xx), dx, yy-y0], axis=-1)
    fit = np.linalg.lstsq(plane[ring], rgb[ring], rcond=None)[0]
    fill = np.clip(plane[disc] @ fit, 0, rgb[disc])
    lighting = source.copy()
    lighting[yy[disc], xx[disc]] = fill[:, ::-1]
    removed = rgb[disc] - lighting[yy[disc], xx[disc], ::-1]
    rows = yy[disc]
    solid_angle = 2*np.pi/w * (np.cos(rows*np.pi/h) - np.cos((rows+1)*np.pi/h))
    flux = removed * solid_angle[:, None]
    moment = (flux @ LUMA) @ ray[disc]
    if np.linalg.norm(moment) == 0:
        raise ValueError("No positive solar energy above the fitted sky")
    sun = moment / np.linalg.norm(moment)
    illuminance = (ray[disc] @ sun) @ flux
    return lighting, dict(sun_direction=sun.tolist(),
                          sun_color=(illuminance / illuminance.max()).tolist(),
                          sun_lux=float(illuminance @ LUMA))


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


def prepare(panorama, directory, size=4096):
    source = cv2.imread(str(panorama), cv2.IMREAD_ANYDEPTH | cv2.IMREAD_COLOR)
    if source is None or not np.isfinite(source).all() or source.min() < 0:
        raise ValueError(f"Expected a nonnegative, finite HDR panorama: {panorama}")
    lighting, recipe = split_sun(source)
    directory.mkdir(parents=True, exist_ok=True)
    for key, name, pixels in [('backdrop', 'rogland_display', source),
                              ('lighting_sky', 'rogland_lighting', lighting)]:
        # A power-of-two encoding scale preserves the peak in half-float storage.
        scale = float(2**max(0, np.ceil(np.log2(max(1., float(pixels.max())) / 65504.))))
        recipe[key] = equal_area(pixels, directory/(name+'.rgba16f'), size, scale)
        if not cv2.imwrite(str(directory/(name+'.hdr')), pixels/scale):
            raise OSError(f"Could not write {name}.hdr")
    (directory/'solar.json').write_text(json.dumps(recipe, indent=2)+'\n', encoding='utf8')
    return recipe


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("panorama", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    prepare(args.panorama, args.directory)
