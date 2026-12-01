"""Cook equal-area Rec.709 skies from Hošek–Wilkie 1.4a. See daylight-LICENSE.txt."""
import json
import math
from pathlib import Path

import numpy as np

SUN_LUX = 100_000.
LUMA = np.array([0.2126, 0.7152, 0.0722])
XYZ_TO_RGB = np.array([[3.2404542, -1.5371385, -0.4985314],
                       [-0.9692660, 1.8760108, 0.0415560],
                       [0.0556434, -0.2040259, 1.0572252]])


def directions(x, y):
    """Inverse of the runtime's equal-area square projection, Y up."""
    diagonal = 1. - abs(x) - abs(y)
    r = 1. - abs(diagonal)
    phi = np.pi / 4 * ((abs(y) - abs(x)) / np.maximum(r, 1e-15) + 1.)
    radial = r * np.sqrt(2. - r * r)
    return (np.copysign(radial * np.cos(phi), x), np.copysign(radial * np.sin(phi), y),
            np.copysign(1. - r * r, diagonal))


class Daylight:
    def __init__(self, scene):
        model = json.loads(Path(__file__).with_name("daylight-fit.json").read_bytes())
        fit = model["scenes"][scene]
        self.sun = np.asarray(fit["direction"]) / np.linalg.norm(fit["direction"])
        self.coefficients = fit["coefficients"]
        self.radiances = np.array(fit["radiances"])
        self.radius = fit["solar_radius"]
        self.disc = np.asarray(fit["solar_xyz"]) @ XYZ_TO_RGB.T
        self.mu = np.linspace(0., 1., len(self.disc))
        # In projected solid angle dΩ cos(γ) = 2π sin²(radius) μ dμ.
        samples = self.disc * self.mu[:, None]
        mean = ((samples[1:] + samples[:-1]) / 2).mean(axis=0)
        normal_rgb = 2 * np.pi * math.sin(self.radius)**2 * mean
        self.scale = SUN_LUX / (normal_rgb @ LUMA)
        self.direct = normal_rgb * self.scale
        self.disc *= self.scale
        y, weights = np.polynomial.legendre.leggauss(96)
        y = (y[:, None] + 1.) / 2
        phi = (np.arange(384) + 0.5) * (2 * np.pi / 384)
        horizontal = np.sqrt(1. - y * y)
        rgb = self.sky(horizontal * np.cos(phi), y, horizontal * np.sin(phi))
        self.sky_illuminance = np.pi * ((weights[:, None] * y) * rgb.mean(axis=1)).sum(axis=0)
        self.ground = model["ground_albedo"] / np.pi * (self.direct * self.sun[1] + self.sky_illuminance)

    def sky(self, x, y, z):
        cosine = np.clip(x * self.sun[0] + y * self.sun[1] + z * self.sun[2], -1., 1.)
        gamma = np.arccos(cosine)
        height = np.maximum(y, 0.)
        xyz = []
        # The nine coefficients use the order in ArHosekSkyModel_GetRadianceInternal.
        for a, b, c, d, e, f, g, h, i in self.coefficients:
            mie = (1 + cosine**2) / (1 + i*i - 2*i*cosine)**1.5
            xyz.append((1 + a * np.exp(b / (height + 0.01))) *
                       (c + d * np.exp(e * gamma) + f * cosine**2 + g * mie + h * np.sqrt(height)))
        return np.maximum(0., (np.stack(xyz, axis=-1) * self.radiances) @ XYZ_TO_RGB.T) * self.scale

    def solar_pixels(self, x, y, size):
        # The 0.51° disc covers few texels. Integrate subtexel coverage and limb radiance.
        offsets = ((np.arange(16) + 0.5) / 16 - 0.5) * 2 / size
        ox, oy = np.meshgrid(offsets, offsets)
        dx, dy, dz = directions(x[:, None] + ox.ravel(), y[:, None] + oy.ravel())
        cosine = dx * self.sun[0] + dy * self.sun[1] + dz * self.sun[2]
        mu = np.sqrt(np.maximum(0., 1. - (1. - cosine**2) / math.sin(self.radius)**2))
        inside = cosine >= math.cos(self.radius)
        return np.stack([(np.interp(mu, self.mu, channel) * inside).mean(axis=1)
                         for channel in self.disc.T], axis=-1)

    def write_map(self, path, size, visible):
        # Keep lighting and visible sun in separate FP16 scales. The metadata
        # restores cd/m² before shading. Leave headroom for sky and filtering.
        scale = (2.**math.ceil(math.log2(self.disc.max() / 32768.))) if visible else 1024.
        grid = (np.arange(size) + 0.5) * (2 / size) - 1
        with path.open("wb") as output:
            for start in range(0, size, 64):
                x, y = np.meshgrid(grid, grid[start:start + 64])
                dx, dy, dz = directions(x, y)
                rgb = np.where((dy >= 0.)[:, :, None], self.sky(dx, dy, dz), self.ground)
                if visible:
                    near = dx*self.sun[0] + dy*self.sun[1] + dz*self.sun[2] > math.cos(self.radius + 5/size)
                    rgb[near] += self.solar_pixels(x[near], y[near], size)
                pixels = np.ones((*y.shape, 4), dtype="<f2")
                pixels[:, :, :3] = rgb / scale
                if not np.isfinite(pixels).all():
                    raise ValueError("daylight exceeds finite binary16 storage")
                pixels.tofile(output)
        return dict(width=size, height=size, mip_levels=1, data=path.name, scale=scale)

    def recipe(self, work):
        return dict(sun_lux=SUN_LUX, sun_direction=self.sun.tolist(),
                    sun_color=(self.direct / self.direct.max()).tolist(),
                    backdrop=self.write_map(work / "display.rgba16f", 2048, True),
                    lighting_sky=self.write_map(work / "lighting.rgba16f", 1024, False))
