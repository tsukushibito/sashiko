"""Check a rendered session against its printed parts and actual game delivery."""
from hashlib import sha256
from io import BytesIO
import json
from xml.etree import ElementTree
from zipfile import ZipFile

import mido
import numpy as np
import soundfile as sf

from .dsp import RATE, db, peak
from .render import analyze


def pcm(path, frames):
    with sf.SoundFile(path) as src:
        if (src.samplerate, src.channels, src.subtype, len(src)) != (RATE, 2, "PCM_24", frames):
            raise ValueError(f"format or frame count mismatch: {path}")
        return src.read(dtype="float32")


def levels(path, frames, loop):
    x = pcm(path, frames)
    stats = analyze(x)
    if stats["clipped"] or stats["peak4x"] > -1 or stats["lufs"] is None:
        raise ValueError(f"clip, insufficient headroom or silence: {path}")
    if stats["mono"] < stats["rms"]-6 or peak(x.mean(axis=0)) > db(-60):
        raise ValueError(f"check stereo cancellation or DC offset: {path}")
    if loop:
        # Catch a larger step than the loudest ordinary adjacent-sample changes.
        # Also audition the musical transition. This only checks continuity.
        limit = np.quantile(np.abs(np.diff(x, axis=0)), .9999)
        if peak(x[-1]-x[0]) > max(limit, db(-80)):
            raise ValueError(f"check loop join: {path}")
    elif peak(x[[0, -1]]) > db(-70):
        raise ValueError(f"unfaded edge: {path}")
    return x, stats


def delivery(bank, name, samples, loop):
    item = json.loads(bank.read(name+".json"))
    digest = item["sha256"]
    n = len(samples)
    audio = bank.read(item["file"])
    if (item["id"] != name or item["file"] != digest+".flac"
            or item["region"] != ([0, n] if loop else None)
            or item["frames"] != n or sha256(audio).hexdigest() != digest
            or not np.array_equal(samples, pcm(BytesIO(audio), n))):
        raise ValueError(f"game bake differs from print: {name}")


def verify_song(out, song, bank):
    name = song["id"]
    n = round(song["bars"]*song["beats"]*60*RATE/song["bpm"])
    master, stats = levels(out / song["file"], n, True)
    midi = mido.MidiFile(out / (name+".mid"), charset="utf-8")
    sheet = ElementTree.parse(out / (name+".musicxml"))
    if (abs(midi.length*RATE-n) > 1 or len(midi.tracks) != len(song["tracks"])+1
            or any(len(part.findall("measure")) != song["bars"] for part in sheet.findall("part"))):
        raise ValueError(f"score duration or instrumentation mismatch: {name}")
    # Quantization is at 24 bits per print. Independent additions may differ
    # by one least significant bit per contributor, including float rounding.
    total = np.zeros_like(master)
    for stem in sorted({t["stem"] for t in song["tracks"]}):
        printed, _ = levels(out / "stems" / (stem+".flac"), n, True)
        delivery(bank, stem, printed, True)
        parts = [t for t in song["tracks"] if t["stem"] == stem]
        mixed = sum(pcm(out / p["file"], n) for p in parts)
        if peak(printed-mixed) > (len(parts)+1)*2**-23:
            raise ValueError(f"drift between parts and {stem}")
        total += printed
    if peak(master-total) > (len(song["tracks"])+1)*2**-23:
        raise ValueError(f"master does not match stems: {name}")
    print(name, stats, flush=True)


def verify(out, banks):
    session = json.loads((out / "session.json").read_bytes())
    for song in session["songs"]:
        with ZipFile(banks / (song["id"]+".zip")) as bank:
            verify_song(out, song, bank)
    fx = session["fx"]
    _, stats = levels(out / fx["file"], fx["stats"]["frames"], False)
    with ZipFile(banks / "effects.zip") as bank:
        for name, info in fx["clips"].items():
            loop = name in fx["loops"]
            x, _ = levels(out / "effects" / (name+".flac"), info["frames"], loop)
            delivery(bank, name, x, loop)
    print("effects", len(fx["clips"]), stats)
