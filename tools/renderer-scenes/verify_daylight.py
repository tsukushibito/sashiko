"""Measure a cooked standard scene independently of the sky generator."""
import argparse
import json
from pathlib import Path

import numpy as np

LUMA = np.array([0.2126, 0.7152, 0.0722])


def measure(package):
    scene = json.loads((package / "scene.json").read_bytes())
    objects = package / "objects"
    settings = scene["settings"]
    sun = np.asarray(settings["sun_direction"])
    env = scene["environment"]
    image = env["maps"][1]
    w, h = image["width"], image["height"]
    texels = np.fromfile(objects / image["data"]["hash"], dtype="<f2", count=w*h*4).reshape(h, w, 4)
    radiance = (texels[:h//2, :, :3] @ LUMA).mean(axis=1) * env["nits_per_unit"]
    edges = np.linspace(0, np.pi/2, h//2 + 1)
    sky = np.pi * np.dot(radiance, np.diff(np.sin(edges)**2))

    backdrop = scene["backdrop"]
    image = backdrop["equal_area_radiance"]
    size = image["width"]
    pixels = np.memmap(objects / image["data"]["hash"], dtype="<f2", mode="r", shape=(size,size,4))
    # Equal-area texels cover 4π/N² sr. Estimate the underlying sky from the
    # narrow annulus just outside the solar disc, then integrate projected radiance.
    grid = (np.arange(size) + 0.5) * 2 / size - 1
    integral, ring = np.zeros(3), np.zeros(3)
    area = 0.
    count = 0
    for start in range(0, size, 64):
        u, v = np.meshgrid(grid, grid[start:start+64])
        z = 1. - abs(u) - abs(v)
        r = 1. - abs(z)
        angle = (abs(v) - abs(u)) / np.maximum(r, 1e-15) * np.pi/4 + np.pi/4
        radius = r*np.sqrt(2. - r*r)
        dot = (np.copysign(radius*np.cos(angle), u)*sun[0]
               + np.copysign(radius*np.sin(angle), v)*sun[1]
               + np.copysign(1.-r*r, z)*sun[2])
        rgb = pixels[start:start+64, :, :3]
        aperture = dot > np.cos(np.radians(0.5))
        annulus = (dot <= np.cos(np.radians(0.5))) & (dot > np.cos(np.radians(0.7)))
        integral += np.sum(rgb[aperture] * dot[aperture, None], axis=0)
        area += dot[aperture].sum()
        ring += rgb[annulus].sum(axis=0, dtype=np.float64)
        count += annulus.sum()
    direct = (integral - area * ring / count) * (4*np.pi / size**2) * backdrop["scale"]
    color = np.asarray(settings["sun_color"])
    light_rgb = color * settings["sun_lux"] / (color @ LUMA)
    return dict(sun_normal_lux=float(direct @ LUMA), light_lux=settings["sun_lux"],
                max_solar_channel_error=float(np.max(np.abs(direct / light_rgb - 1))),
                sky_horizontal_lux=float(sky),
                sun_horizontal_lux=float(settings["sun_lux"] * sun[1]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", choices=["bistro", "sponza"])
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    from daylight import Daylight
    reference = Daylight(args.scene)
    values = measure(args.package)
    print(json.dumps(values, indent=2))
    if not (values["light_lux"] == 100_000 and values["max_solar_channel_error"] <= .01 and
            np.isclose(values["sky_horizontal_lux"], reference.sky_illuminance @ LUMA, rtol=.02)):
        raise SystemExit("cooked daylight exceeds the 1% solar or 2% sky tolerance")
