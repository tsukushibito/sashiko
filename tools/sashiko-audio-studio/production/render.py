"""Render instruments separately and print a common gain, including headroom for effects."""
import hashlib
import math
import warnings

import numpy as np
import pyloudnorm as pyln
import soundfile as sf
from scipy import signal

from .dsp import RATE, add, db, filter_audio, frames, peak, reverb
from .library import voice


def loudness(x):
    if len(x) < RATE//2:
        x = np.pad(x, ((0, RATE//2-len(x)), (0, 0)))
    with warnings.catch_warnings():
        # Fully gated silence is reported as -inf by the meter.
        warnings.simplefilter("ignore", RuntimeWarning)
        return float(pyln.Meter(RATE).integrated_loudness(x.astype('float64')))


def intersample(x):
    # Bound temporary storage even for full playthroughs. Discard filter edges
    # within the file, retaining real track boundaries.
    step = RATE*4
    result = 0.
    for i in range(0, len(x), step):
        start = max(0, i-48)
        y = signal.resample_poly(x[start:i+step+48], 4, 1, axis=0)
        result = max(result, peak(y[(i-start)*4:(i-start+step)*4]))
    return result


def decibels(v):
    return 20 * math.log10(max(1e-9, v))


def analyze(x):
    if x.ndim != 2 or x.shape[1] != 2 or not len(x) or not np.isfinite(x).all():
        raise ValueError("expected nonempty finite stereo audio")
    lu = loudness(x)
    stats = dict(lufs=lu if math.isfinite(lu) else None,
                 peak=decibels(peak(x)), peak4x=decibels(intersample(x)),
                 rms=decibels(np.sqrt(np.mean(x*x))),
                 mono=decibels(np.sqrt(np.mean(x.mean(axis=1)**2))),
                 seam=decibels(peak(x[0]-x[-1])))
    return dict(frames=len(x), clipped=int((np.abs(x) >= 1).sum()),
                **{k: round(v, 2) if v is not None else None for k, v in stats.items()})


def write(path, x):
    if not len(x) or not np.isfinite(x).all() or peak(x) >= 1:
        raise ValueError(f"invalid level or empty render: {path}")
    path.parent.mkdir(parents=True, exist_ok=True)
    sf.write(path, x, RATE, subtype="PCM_24")


def perform(song, part, lib):
    # Identical random sequence for a part in a solo or a full mix.
    salt = int.from_bytes(hashlib.sha256(part.name.encode()).digest()[:4], "little")
    rng = np.random.default_rng(song.seed+salt)
    a = part.articulation
    size = frames(song.seconds(song.length))
    out = np.zeros((size, 2), np.float32)
    for i, n in enumerate(sorted(part.notes, key=lambda n: n.tick)):
        patch = part.forte if part.forte and n.velocity >= 78 else part.patch
        start = song.seconds(n.tick)+(n.delay_ms-a.lead_ms+rng.uniform(-1, 1)*a.jitter_ms)/1000
        intensity = ((n.velocity+rng.uniform(-1, 1)*min(3, n.velocity/4))/80)**1.38
        samples = voice(lib, patch, n.key, i % 2, song.seconds(n.length), a, part.pan)
        add(out, samples, frames(start), intensity, loop=True)
    # Warm the filters with the previous iteration instead of zero-padding.
    guard = min(size, frames(.4))
    dry = filter_audio(np.concatenate((out[-guard:], out)), a.low, a.high)[guard:].copy()
    dry += db(part.send)*reverb(dry, song.room, song.seed, loop=True)
    return dry * db(part.level)


def mix(song, lib, target, ceiling=-6, *, parts=None):
    """Return post-fader parts. A single scalar preserves all stem relationships."""
    song.check()
    rendered = {p.name: perform(song, p, lib) for p in song.parts
                if parts is None or p.name in parts}
    if not rendered:
        raise ValueError("empty selection")
    total = sum(rendered.values())
    lu = loudness(total)
    if not math.isfinite(lu):
        raise ValueError("inaudible mix")
    gain = min(db(target-lu), db(ceiling)/intersample(total))
    for x in rendered.values():
        x *= gain
    return rendered
