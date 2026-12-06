import unittest

import numpy as np

from reference import integrate


class ProbeIntegration(unittest.TestCase):
    def test_constant_radiance_and_known_distance(self):
        rng = np.random.default_rng(123)
        rays = np.zeros((256, 2, 4))
        dirs = rng.normal(size=(256, 3))
        rays[:, 0, :3] = dirs / np.linalg.norm(dirs, axis=1, keepdims=True)
        rays[:, 1] = [0.25, 0.5, 1, 1]
        rays[:, 0, 3] = 2
        rays[:32, 0, 3] = 0.1
        rays[:32, 1] = 100
        result = integrate(rays, np.ones(3), 0.05)
        # Undo first-frame brightness limiting and decode E/pi for constant L.
        decoded = 2 * (result[:64, :3] * 4)**5
        np.testing.assert_allclose(decoded, np.tile([0.25, 0.5, 1], (64, 1)))
        np.testing.assert_allclose(2 * result[64:320, :2], np.tile([2, 4], (256, 1)))
        self.assertEqual(result[-1, 3], 1)
        rays[:9, 0, 3] = -0.01
        self.assertEqual(integrate(rays, np.ones(3), 0.05)[-1, 3], -1)


if __name__ == "__main__":
    unittest.main()
