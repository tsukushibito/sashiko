"""Resample the MIT compact KEMAR measurements to the engine grid.
Bill Gardner and Keith Martin, MIT Media Lab, 1994. See the accompanying notice.
"""
import hashlib
import io
import math
from pathlib import Path
import re
import struct
import sys
import wave
import zipfile

source = Path(sys.argv[1]).read_bytes()
if hashlib.sha256(source).hexdigest() != "0bcd69f8e8760cf8eacff4a89594ceca7d44fb94f28ecf0bf19970003bbfb3e0":
    raise ValueError("unexpected KEMAR archive")
archive = zipfile.ZipFile(io.BytesIO(source))
output = bytearray()
for elevation in range(-40, 91, 10):
    entries = {int(m[1]): f for f in archive.namelist()
               if (m := re.fullmatch(f"elev{elevation}/H{elevation}e([0-9]+)a.wav", f))}
    for azimuth in range(0, 181, 10):
        key = min(entries, key=lambda a: (abs(a-azimuth), a))
        with wave.open(io.BytesIO(archive.read(entries[key]))) as w:
            pcm = list(struct.iter_unpack("<hh", w.readframes(128)))
        for i in range(140):
            x = i * 44100 / 48000
            values = [0., 0.]
            for j in range(max(0, int(x)-15), min(128, int(x)+17)):
                a = math.pi * (x-j)
                k = (math.sin(a)/a if a else 1.) * (0.5 + 0.5 * math.cos(a/16))
                for c in range(2):
                    values[c] += pcm[j][c] * k
            output.extend(struct.pack("<hh", *(max(-32768, min(32767, round(v))) for v in values)))
(Path(__file__).resolve().parents[2]/"crates/sashiko-audio/src/spatial/kemar.bin").write_bytes(output)
