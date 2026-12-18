"""Independently integrate GGX and check the shared EON calibration grid."""

import numpy as np
from scipy.stats import qmc

from reference import balance_table

SIZE = 33


def ggx_albedo(mu, roughness, disk):
    """GGX visible-normal integration for fixed outgoing direction (Heitz 2018)."""
    mu = max(mu, 1e-8)
    vx = np.sqrt(1 - mu**2)
    alpha = max(roughness**2, 0.001)
    length = np.hypot(alpha * vx, mu)
    sx, sz = alpha * vx / length, mu / length
    x, y = disk
    blend = 0.5 * (1 + sz)
    y = (1 - blend) * np.sqrt(1 - x * x) + blend * y
    z = np.sqrt(np.maximum(0, 1 - x * x - y * y))
    hx, hy, hz = alpha * (-sz * y + sx * z), alpha * x, sx * y + sz * z
    norm = np.sqrt(hx * hx + hy * hy + hz * hz)
    vh = np.clip((vx * hx + mu * hz) / norm, 0, 1)
    nl = np.maximum(0, 2 * vh * hz / norm - mu)
    vis = (
        nl
        * (mu + length)
        / (nl * length + mu * np.hypot(nl, alpha * np.sqrt(1 - nl * nl)))
    )
    return np.mean((0.04 + 0.96 * (1 - vh) ** 5) * vis)


def white_kernel(nl, nv, roughness):
    # Exact azimuthal average of pi times the reciprocal white EON substrate.
    r = 0.4 * roughness
    a = 1 - r * (1 - 1 / (1.5 - 2 / (3 * np.pi)))
    q = np.sqrt((1 - nl**2) * (1 - nv**2))
    single = a * (1 + r * q / np.pi * (1 / np.maximum(nl, nv) - 1))
    multi = 1 - a * (1 + r * 0.262048 * (1 - 0.5 * (nl + nv)))
    return single + multi


def make_table():
    samples = qmc.Sobol(2, scramble=True, seed=39).random_base2(13)
    radius, phi = np.sqrt(samples[:, 0]), samples[:, 1] * (2 * np.pi)
    disk = radius * np.cos(phi), radius * np.sin(phi)
    nodes, weights = np.polynomial.legendre.leggauss(96)
    nodes = (nodes + 1) / 2
    weights *= nodes  # cosine-weighted projected solid angle, divided by pi
    grid = np.linspace(0, 1, SIZE)
    mu = grid**2
    table = np.empty((SIZE, SIZE, 2))
    for row, spec in enumerate(grid):
        target, sample_target = np.split(
            [1 - ggx_albedo(x, spec, disk) for x in np.r_[nodes, mu]], [len(nodes)]
        )
        for d in (0, 1):
            matrix = white_kernel(nodes[:, None], nodes, d) * weights
            factor = np.ones_like(nodes)
            for _ in range(64):
                factor *= np.sqrt(target / (factor * (matrix @ factor)))
            table[row, :, d] = sample_target / (
                white_kernel(mu[:, None], nodes, d) @ (weights * factor)
            )
    return table.astype("<f2")


if __name__ == "__main__":
    np.testing.assert_array_equal(make_table(), balance_table())
    print(f"Verified both binary16 endpoints in all {SIZE * SIZE} EON cells.")
