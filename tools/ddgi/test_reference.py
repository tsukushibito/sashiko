import unittest

import numpy as np

from reference import integrate


class ProbeIntegration(unittest.TestCase):
    def test_constant_radiance_and_known_distance(self):
        rays = np.zeros((64, 3, 4))
        axes = np.concatenate((np.eye(3), -np.eye(3)))
        rays[:, 0, :3] = axes[np.arange(64) % 6]
        rays[:, 0, 3] = 2
        rays[:, 2, :3] = [0.25, 0.5, 1]
        result = integrate(rays)
        np.testing.assert_allclose(result[:, 1, :3], np.tile([0.25, 0.5, 1], (54, 1)))
        np.testing.assert_allclose(result[:, 2], np.tile([2, 4, 1, 0], (54, 1)))
        np.testing.assert_array_equal(result[:, 0], 0)
        rays[:17, 0, 3] = -2
        np.testing.assert_array_equal(integrate(rays)[:, 2, 2], 0)


if __name__ == "__main__":
    unittest.main()
