"""Check the ratio gain and observation-only detector against GPU checkpoints."""

import numpy as np


def check_update(previous, state, index):
    age = state[:, :, 3, 0]
    updated = state[:, :, 3, 3] == index + 1
    # Independent evaluation from consecutive GPU states.
    weights = [0.299, 0.587, 0.114]
    difference = state[:, :, 1, :3].astype("f8") - previous[:, :, 0, :3]
    power = (difference**2) @ weights
    noise = np.maximum(state[:, :, 2, :3] @ weights, 1e-12)
    target = power / (power + noise)
    np.testing.assert_allclose(
        state[:, :, 2, 3][updated], target[updated], atol=2e-6, rtol=1e-5
    )
    trend = state[:, :, 1, :3].astype("f8") - state[:, :, 4, :3]
    trend_power = (trend**2) @ weights
    old_age = previous[:, :, 3, 0]
    evidence = np.where(old_age >= 64, np.maximum(trend_power, power), trend_power)
    streak = np.where(
        evidence >= 0.64 * noise, np.minimum(4, previous[:, :, 3, 1] + 1), 0
    )
    # Allow the CPU/GPU rounding tolerance at the two discrete decision boundaries.
    away = (abs(evidence / noise - 0.64) > 1e-5) & (
        abs(trend_power / noise - 0.16) > 1e-5
    )
    tested = updated & away
    np.testing.assert_array_equal(streak[tested], state[:, :, 3, 1][tested])
    aged = np.where(trend_power <= 0.16 * noise, np.minimum(64, old_age + 1), old_age)
    np.testing.assert_array_equal(np.where(streak >= 4, 0, aged)[tested], age[tested])
    confirmed = state[:, :, 3, 1] == 4
    start_gain = np.where(
        confirmed, np.maximum(previous[:, :, 0, 3], target), previous[:, :, 1, 3]
    )
    actual = state[:, :, 0, 3]
    np.testing.assert_allclose(
        actual[updated],
        (start_gain * (1 - (age / 64) ** 2))[updated],
        atol=2e-6,
        rtol=1e-5,
    )
    waking = state[:, :, 3, 2] > previous[:, :, 3, 2]
    return actual, waking, updated
