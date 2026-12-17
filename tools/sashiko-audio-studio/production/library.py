"""Hash-pinned recordings and the offline multisampler. No runtime networking."""
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import subprocess
from urllib.parse import quote
from urllib.request import urlopen

import numpy as np
import soundfile as sf

from .dsp import RATE, db, edges, filter_audio, frames, peak, resample, stereo


def verify(path, digest):
    if not path.is_file() or sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"missing/damaged recording {path}, run fetch")


class Library:
    def __init__(self, index, cache):
        data = json.loads(Path(index).read_bytes())
        self.cache = Path(cache)
        self.sources = data["sources"]
        self.patches = data["patches"]

    def fetch(self):
        """Materialise only the files in the project lock, verifying before publication."""
        self.cache.mkdir(parents=True, exist_ok=True)
        requests = {}
        for regions in self.patches.values():
            for key, source, name, digest in regions:
                entry = self.sources[source]
                if "archive" in entry:
                    requests[entry["sha256"]] = entry["archive"]
                else:
                    requests[digest] = entry["base"] + quote(name)

        def download(pair):
            digest, url = pair
            path = self.cache / digest
            if path.is_file() and sha256(path.read_bytes()).hexdigest() == digest:
                return
            with urlopen(url, timeout=90) as response:
                data = response.read()
            if sha256(data).hexdigest() != digest:
                raise ValueError(f"hash mismatch: {url}")
            path.write_bytes(data)

        with ThreadPoolExecutor(4) as workers:
            list(workers.map(download, requests.items()))
        for regions in self.patches.values():
            for key, source, name, digest in regions:
                entry = self.sources[source]
                path = self.cache / digest
                if "archive" in entry:
                    # Read exactly one member, never unpack a third-party tree.
                    audio = subprocess.check_output(
                        ["tar", "-xOf", str(self.cache / entry["sha256"]), name])
                    if sha256(audio).hexdigest() != digest:
                        raise ValueError(f"bad archive member: {name}")
                    path.write_bytes(audio)
                verify(path, digest)

    @lru_cache(maxsize=192)
    def read(self, digest):
        path = self.cache / digest
        verify(path, digest)
        data, rate = sf.read(BytesIO(path.read_bytes()), always_2d=True, dtype="float32")
        if data.shape[1] not in (1, 2) or not np.isfinite(data).all() or peak(data) < 1e-6:
            raise ValueError(f"invalid recording: {digest}")
        return np.broadcast_to(data, (len(data), 2)), rate

    def sample(self, name, take=0, *, offset=0, seconds=None, speed=1):
        """Cut a recording in source seconds. All DSP downstream uses project rate."""
        regions = self.patches[name]
        audio, sr = self.read(regions[take % len(regions)][3])
        start = round(offset*sr)
        end = None if seconds is None else start + round(seconds*sr)
        if not 0 <= start < len(audio) or speed <= 0 or (end is not None and end <= start):
            raise ValueError("invalid recording edit")
        return resample(audio[start:end], RATE / (sr*speed)).copy()

    @lru_cache(maxsize=256)
    def note(self, patch, key, alternate=0):
        """Regions with the same root are round robins. Root includes pitch correction."""
        regions = self.patches[patch]
        root = min(regions, key=lambda r: abs(round(r[0])-key))[0]
        takes = [r for r in regions if round(r[0]) == round(root)]
        pitch, _, name, digest = takes[alternate % len(takes)]
        if abs(key - round(pitch)) > 7:
            raise ValueError(f"out of range: {patch} {key}, nearest {name}")
        data, sr = self.read(digest)
        speed = 2**((key-pitch)/12)
        # Keep the noise floor and breath immediately before the voiced attack.
        head = np.abs(data[:sr*2]).max(axis=1)
        start = max(0, int(np.argmax(head > head.max()*.045)) - round(.009*sr))
        x = resample(data[start:start+round(sr*speed*7)], RATE / (sr*speed))
        x = filter_audio(x, 28, 16_000)
        # Calibrate using the loudest 50 ms, not the silence in the release.
        window = frames(.05)
        y = x[:len(x)//window*window].reshape(-1, 2*window)
        level = np.sqrt(np.max(np.mean(y*y, axis=1)))
        if level < 1e-7:
            raise ValueError(f"silent note: {name}")
        return x * (db(-18) / level)


def shape(x, duration, attack, release, bloom):
    """Independent note-off, expression swell and release, without mutating the cache."""
    n = min(len(x), frames(duration + release))
    y = x[:n].copy()
    if bloom:
        t = np.minimum(np.arange(n) / max(1, frames(duration)), 1)
        y *= (1 - bloom * (.55 + .45*np.cos(t*1.7*np.pi)))[:, None]
    return edges(y, min(attack, duration*.65), min(release, n/RATE*.6))


def voice(library, patch, pitch, alternate, duration, articulation, pan):
    x = library.note(patch, pitch, alternate)
    y = shape(x, duration * articulation.gate, articulation.attack,
              articulation.release, articulation.bloom)
    return stereo(y, pan, articulation.width)
