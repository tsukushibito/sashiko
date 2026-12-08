"""Summarize valid directional observations from the instrumented persistent estimator."""

from collections import defaultdict, deque

import numpy as np

from sun_hybrid import WEIGHTS


def quantiles(values):
    return dict(n=int(values.size), **{
        f"p{p}": float(np.percentile(values, p)) if values.size else None
        for p in (50, 90, 99)
    })


class WakeEvents:
    def __init__(self, state, reference, *, all_observations=False):
        self.goal = reference @ WEIGHTS
        self.prev = state
        n = len(state)
        self.start = np.zeros(n, int)
        self.first = np.zeros(n, int)
        self.lock = np.zeros(n, int)
        self.resets = np.zeros(n, int)
        self.pauses = np.zeros(n, int)
        self.skips = np.zeros(n, int)
        self.n = np.zeros(n, int)
        self.raw = np.zeros(n)
        self.clipped = np.zeros((n, 3))
        self.all_observations = all_observations
        if all_observations:
            self.all_n = np.zeros(n, int)
            self.all_raw = np.zeros(n)
            self.all_clipped = np.zeros((n, 3))
        self.locked_mean = np.zeros((n, 3), "f4")
        self.locked_short = np.zeros((n, 3), "f4")
        self.locked_once = np.zeros(n, bool)
        self.pending = deque()
        self.changes = defaultdict(lambda: np.zeros(6))
        self.lock_errors = defaultdict(lambda: np.zeros(6))
        self.durations = defaultdict(list)

    def error_change(self, phase, name, delay, before, after):
        delta = after - before
        row = self.changes[phase, name, delay]
        row += [len(delta), (delta < -1e-9).sum(), (delta > 1e-9).sum(),
                before.sum(), after.sum(), (np.abs(delta) <= 1e-9).sum()]

    def update(self, state, index, frame):
        updated = state[:, 3, 3] == index + 1
        reason = state[:, 2, 3]
        old_age, age = self.prev[:, 3, 0], state[:, 3, 0]
        wake = updated & (old_age == 64) & (age == 0)
        np.testing.assert_array_equal(wake, updated & (reason >= 1) & (reason <= 3))
        restart = updated & (reason == 4)
        lock = updated & (old_age < 64) & (age == 64)
        phase = "tail" if frame > 540 else "first9s"
        current = state[:, 0, :3] @ WEIGHTS
        recent = state[:, 1, :3]
        err = abs(current - self.goal)
        ids = np.flatnonzero(wake)
        before = abs(self.prev[ids, 0, :3] @ WEIGHTS - self.goal[ids])
        for code, name in ((1, "strong"), (2, "weak"), (3, "both")):
            keep = reason[ids] == code
            self.error_change(phase, name, 0, before[keep], err[ids[keep]])
        self.pending.append((ids, reason[ids], before, phase))
        if len(self.pending) > 12:
            old_ids, codes, old_err, old_phase = self.pending.popleft()
            for code, name in ((1, "strong"), (2, "weak"), (3, "both")):
                keep = codes == code
                self.error_change(old_phase, name, 12, old_err[keep], err[old_ids[keep]])

        self.first[wake & (self.first == 0)] = frame
        self.start[wake] = frame
        for counter in (self.n, self.raw, self.clipped, self.pauses, self.skips, self.resets):
            counter[wake] = 0
        # Keep only observations within the current wake-to-hold episode.
        active = ((self.start > 0) & (old_age < 64)) | wake
        accepted = active & updated
        self.n += accepted
        self.raw[accepted] += state[accepted, 4, 3]
        # Invert the short EMA to recover each actual firefly-limited RGB observation.
        limited = self.prev[:, 1, :3] + (recent - self.prev[:, 1, :3]) / .08
        if self.all_observations:
            self.all_n += updated
            self.all_raw += np.where(updated, state[:, 4, 3], 0.)
            self.all_clipped += np.where(updated[:, None], limited, 0.)
        self.clipped[accepted] += limited[accepted]
        self.pauses += active & updated & ~restart & ~wake & (age == old_age)
        self.skips += active & ~updated
        self.resets += active & restart
        done = lock & (self.start > 0)
        if done.any():
            self.lock[done & (self.lock == 0)] = frame
            self.locked_once[done] = True
            self.locked_short[done] = recent[done]
            mean = self.clipped[done] / self.n[done, None]
            self.locked_mean[done] = mean
            goal = self.goal[done]
            errors = [abs(v - goal) for v in (
                self.raw[done] / self.n[done], mean @ WEIGHTS,
                recent[done] @ WEIGHTS, current[done],
            )]
            self.lock_errors[phase] += [done.sum(), *(v.sum() for v in errors), goal.sum()]
            for key, value in (("elapsed_frames", frame - self.start + 1),
                               ("accepted", self.n), ("paused", self.pauses),
                               ("skipped", self.skips), ("restarts", self.resets)):
                self.durations[key].append(value[done].astype("i2"))
            self.start[done] = 0
        self.prev = state

    def report(self):
        def changes(row):
            n, improved, worsened, before, after, equal = row
            return dict(n=int(n), improved=int(improved), worsened=int(worsened),
                        equal=int(equal), error_before=before / n if n else None,
                        error_after=after / n if n else None)

        return dict(
            wake={"_".join(map(str, k)): changes(v) for k, v in self.changes.items()},
            hold={k: dict(n=int(v[0]), **dict(zip(
                ("raw_mae", "limited_mae", "short_mae", "display_mae", "reference_mean"),
                v[1:] / v[0]))) for k, v in self.lock_errors.items()},
            completed_episodes={k: quantiles(np.concatenate(v)) for k, v in self.durations.items()},
            first_wake=quantiles(self.first[self.first > 0]),
            first_hold_after_on=quantiles(self.lock[self.lock > 0]),
            woke_without_subsequent_hold=int(((self.first > 0) & (self.lock == 0)).sum()),
            never_woke=int((self.first == 0).sum()),
            currently_tracking_after_wake=int((self.start > 0).sum()),
        )
