"""Offline audio. Time is in seconds, buffers are float32 (frames, 2) at 48 kHz."""
from functools import lru_cache
from fractions import Fraction

import numpy as np
from scipy import signal

RATE = 48_000


def db(level):
    return 10 ** (level / 20)


def frames(seconds):
    return round(seconds * RATE)


def time(seconds):
    return np.arange(frames(seconds)) / RATE


def stereo(x, pan=0, width=1):
    """Mid/side width before constant-power placement. Unity at centre."""
    if not -1 <= pan <= 1:
        raise ValueError("pan outside [-1,1]")
    if x.ndim == 1:
        x = np.column_stack((x, x))
    elif width != 1:
        centre = x.mean(axis=1, keepdims=True)
        x = centre + (x - centre) * width
    return np.asarray(x * np.sqrt([1 - pan, 1 + pan]), dtype=np.float32)


def edges(x, attack=.002, release=.018):
    """De-click a new buffer in place."""
    for duration, samples in ((attack, x), (release, x[::-1])):
        n = min(len(samples), frames(duration))
        if n:
            gain = np.sin(np.linspace(0, np.pi / 2, n)) ** 2
            samples[:n] *= gain if x.ndim == 1 else gain[:, None]
    return x


def resample(x, ratio):
    """Play tape slower for ratios > 1. Anti-alias both transpositions."""
    rate = Fraction(float(ratio)).limit_denominator(1600)
    if rate.numerator <= 0:
        raise ValueError("invalid length ratio")
    return signal.resample_poly(x, rate.numerator, rate.denominator, axis=0)


def filter_audio(x, low=0, high=0, order=2):
    for hz, kind in ((low, "highpass"), (high, "lowpass")):
        if hz:
            sos = signal.butter(order, hz, btype=kind, fs=RATE, output="sos")
            x = signal.sosfilt(sos, x, axis=0)
    return x.astype(np.float32, copy=False)


def peak(x):
    return float(np.abs(x).max(initial=0))


def peak_to(x, level):
    scale = peak(x)
    if not np.isfinite(scale) or scale < 1e-8:
        raise ValueError("empty or invalid signal")
    return x * (db(level) / scale)


def add(dst, src, start, gain=1, *, loop=False):
    """Mix at a signed frame offset. Wrap the entire release across a loop."""
    if loop:
        if not len(dst):
            raise ValueError("cannot loop an empty buffer")
        start %= len(dst)
    elif start < 0:
        src = src[-start:]
        start = 0
    while len(src) and start < len(dst):
        n = min(len(src), len(dst) - start)
        dst[start:start+n] += src[:n] * gain
        if not loop:
            break
        src, start = src[n:], 0


def seamless(x, overlap):
    """Crossfade the overhang into the beginning of a noise bed."""
    n = frames(overlap)
    if not 0 < n <= len(x) // 2:
        raise ValueError("invalid overlap")
    phase = np.linspace(0, np.pi / 2, n)[:, None]
    out = x[:-n].copy()
    out[:n] = x[-n:] * np.cos(phase) + x[:n] * np.sin(phase)
    return out


@lru_cache(maxsize=8)
def reflections(rt, seed):
    """Decorrelated stereo field, early rock reflections and a darker diffuse tail."""
    rng = np.random.default_rng(seed)
    t = time(rt * 1.22)
    ir = np.zeros((len(t), 2), np.float32)
    for ch in (0, 1):
        noise = rng.standard_normal(len(t))
        low = filter_audio(noise, 160, 2700)
        air = filter_audio(noise, 2600, 9700)
        spread = np.clip((t - .032) / .045, 0, 1)
        tail = spread * (low * .001**(t/rt) + .52 * air * .001**(t/(rt*.54)))
        ir[:, ch] = tail / np.linalg.norm(tail)
        for i, delay in enumerate((.021, .034, .049, .068, .097, .154, .239)):
            k = frames(delay * (1 + rng.uniform(-.11, .11)))
            if k < len(t):
                ir[k, ch] += (-1)**(i+ch) * .24 * .86**i
    return ir


def reverb(x, rt=2.5, seed=421, *, loop=False):
    """Return a wet signal the length of x. Keep the tail in circular renders."""
    taps = reflections(rt, seed)
    source = x * .3 + x.mean(axis=1, keepdims=True) * .7
    wet = signal.oaconvolve(source, taps, axes=0)
    out = wet[:len(x)].copy()
    if loop:
        add(out, wet[len(x):], 0, loop=True)
    return out


class Layers:
    """A reusable one-shot or ambience session with sample-aligned overdubs."""

    def __init__(self, seconds):
        self.audio = np.zeros((frames(seconds), 2), np.float32)

    def layer(self, x, level, at=0, pan=0, width=1, speed=1):
        if speed != 1:
            x = resample(x, 1 / speed)
        add(self.audio, peak_to(stereo(x, pan, width), level), frames(at))
        return self

    def finish(self, level, wet=-16, rt=1.6, release=.15, low=45, high=16000):
        x = filter_audio(self.audio, low, high)
        if wet is not None:
            x += reverb(x, rt) * db(wet)
        return peak_to(edges(x, .0007, release), level)


def modes(frequency, partials, length, strike=.002):
    """One damped resonator per (frequency ratio, linear gain, decay time)."""
    t = time(length)
    y = np.zeros_like(t)
    for ratio, gain, decay in partials:
        hz = frequency * ratio
        if 0 < hz < RATE / 2:
            y += gain * np.exp(-t/decay) * np.sin(2*np.pi*hz*t)
    return edges(y, strike, .07)


def sweep(points, length):
    """Sine oscillator with phase-continuous frequency breakpoints."""
    t = time(length)
    frequency = np.interp(t, *zip(*points))
    return np.sin(2*np.pi/RATE * np.cumsum(frequency))


def noise(rng, length, low, high, envelope):
    t = time(length)
    x = filter_audio(rng.standard_normal(len(t)), low, high)
    return x * np.interp(t, *zip(*envelope))
