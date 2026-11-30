from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import cv2
import numpy as np

from solar import LUMA, directions, prepare, split_sun


class SolarTests(unittest.TestCase):
    def test_encoded_backdrop_preserves_rgb_radiance_and_scale(self):
        panorama = np.full((1024, 2048, 3), [32, 64, 128], dtype=np.float32)
        panorama[511:514, 1022:1025] = 131072
        with TemporaryDirectory() as temp:
            directory = Path(temp)
            source = directory / "input.hdr"
            self.assertTrue(cv2.imwrite(str(source), panorama))
            recipe = prepare(source, directory, size=129)
            entry = recipe["backdrop"]
            encoded = np.fromfile(directory / entry["data"], dtype="<f2").reshape(129, 129, 4)
            self.assertEqual(entry["scale"], 4)
            np.testing.assert_array_equal(encoded[-1, 0, :3] * entry["scale"], [128, 64, 32])
            np.testing.assert_array_equal(encoded[:, :, 3], 1)

    def test_disc_at_panorama_seam_conserves_projected_energy(self):
        height, width = 1024, 2048
        y, x = np.mgrid[0:height, 0:width]
        center = directions(0, 409, width, height)
        rays = directions(x, y, width, height)
        disc = rays @ center > np.cos(np.radians(0.26))
        source = np.full((height, width, 3), 25, dtype=np.float32)
        source[disc] += [30000, 60000, 90000]  # BGR
        source[300:310, 800:815] = [180, 200, 220]  # Bright cloud outside the disc.
        sky, sun = split_sun(source)
        np.testing.assert_array_equal(sky[~disc], source[~disc])
        np.testing.assert_allclose(sky[disc], 25, atol=1e-5)
        np.testing.assert_allclose(sun["sun_direction"], center, atol=1e-5)
        # Project onto a horizontal receiver independently of the extractor.
        row = y[disc]
        omega = (np.cos(np.pi*row/height)-np.cos(np.pi*(row+1)/height))*2*np.pi/width
        expected = np.sum((source[disc, ::-1]-25) * (rays[disc, 1]*omega)[:, None], axis=0)
        tint = np.asarray(sun["sun_color"])
        actual = tint * sun["sun_lux"] * sun["sun_direction"][1] / (tint @ LUMA)
        np.testing.assert_allclose(actual, expected, rtol=1e-6)


if __name__ == "__main__":
    unittest.main()
