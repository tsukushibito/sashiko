"""Generate a redistributable four-track test session and verify the input formats."""
from pathlib import Path
import argparse
import math
import struct
import wave
import tempfile
import av
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools/sashiko-audio-studio"))
from cook import RATE, cook


def generate(output, codecs):
    with tempfile.TemporaryDirectory() as work:
        for i, (name, codec, ext) in enumerate([("tone", None, "wav"), ("bass", "libvorbis", "ogg"),
                                               ("pulse", "libopus", "opus"), ("pad", "libmp3lame", "mp3")]):
            path = Path(work) / (name + ".wav")
            hz = [440, 110, 659.25, 329.63][i]
            with wave.open(str(path), "wb") as f:
                f.setparams((1, 2, RATE, 0, "NONE", ""))
                beat = b"".join(struct.pack("<h", int(4096 * math.sin(math.tau * hz * n / RATE)
                                    * math.sin(math.pi * n / (RATE // 2)) ** (1 if i != 2 else 12)))
                                for n in range(RATE // 2))
                f.writeframes(beat * 12)
            item = cook(path, output, name, "stream", [0, 6 * RATE])
            assert item["frames"] == RATE * 6
            if codecs and codec:
                encoded = path.with_suffix("." + ext)
                with av.open(str(path)) as src, av.open(str(encoded), mode="w") as dest:
                    st = dest.add_stream(codec, rate=RATE)
                    st.layout = "mono"
                    for frame in src.decode(audio=0):
                        for p in st.encode(frame):
                            dest.mux(p)
                    for p in st.encode(None):
                        dest.mux(p)
                check = cook(encoded, output, "test_" + ext)
                assert abs(check["frames"] - item["frames"]) < 2048, check["frames"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--codecs", action="store_true")
    opts = parser.parse_args()
    generate(opts.output, opts.codecs)
