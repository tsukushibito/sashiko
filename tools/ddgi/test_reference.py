import unittest

import numpy as np

from reference import integrate


class ProbeIntegration(unittest.TestCase):
    def test_constant_radiance_and_known_distance(self):
        rays = np.zeros((64, 2, 4))
        axes = np.concatenate((np.eye(3), -np.eye(3)))
        rays[:, 0, :3] = axes[np.arange(64) % 6]
        rays[:, 1, 3] = 1
        rays[:, 0, 3] = 2
        rays[:, 1, :3] = [0.25, 0.5, 1]
        result = integrate(rays)
        np.testing.assert_allclose(result[:, 0, :3], np.tile([0.25, 0.5, 1], (54, 1)))
        np.testing.assert_allclose(result[:, 1], np.tile([2, 4, 1, 0], (54, 1)))
        rays[:17, 0, 3] = -2
        np.testing.assert_array_equal(integrate(rays)[:, 1, 2], 0)

    def test_solid_angle_measures_radiance_distance_and_backfaces(self):
        # Two populations looking in the same direction cover equal solid angles.
        # One population contains only a quarter of the total ray count.
        rays = np.zeros((64, 2, 4))
        rays[:, 0, 0] = 1
        rays[:16, 0, 3] = -2
        rays[16:, 0, 3] = 4
        rays[:16, 1, 3], rays[16:, 1, 3] = 30 / 16, 2 / 3
        rays[:16, 1, :3] = 4
        # Provide a small common component toward the other cube faces so
        # all 54 bins have support, without changing the +X measurement.
        rays[16:22, 0, :3] = [[0,1,0], [0,-1,0], [0,0,1], [0,0,-1], [-1,0,0], [-1,0,0]]
        rays[22:, 1, 3] = 30 / 42
        result = integrate(rays)
        np.testing.assert_allclose(result[4, 0, :3], 2)
        np.testing.assert_allclose(result[4, 1], [3, 10, 0, 0])


if __name__ == "__main__":
    unittest.main()
