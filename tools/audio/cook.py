"""Cook audio into a portable FLAC plus a frame index. Publish the JSON last."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import av

RATE = 48000


def cook(source, output, name, mode=None, region=None, generation=1):
    output.mkdir(parents=True, exist_ok=True)
    if not name or not all(c.isalnum() or c in "-_" for c in name):
        raise ValueError("expected an asset name")
    with tempfile.TemporaryDirectory(dir=output) as temp:
        path = Path(temp) / "clip.flac"
        with av.open(str(source)) as src, av.open(str(path), "w", format="flac") as dst:
            stream = src.streams.audio[0]
            channels = stream.codec_context.channels
            if channels not in (1, 2):
                raise ValueError("expected mono or stereo")
            encoder = dst.add_stream("flac", rate=RATE)
            encoder.layout = "mono" if channels == 1 else "stereo"
            encoder.codec_context.format = "s32"
            for frame in src.decode(stream):
                frame.pts = None
                for packet in encoder.encode(frame):
                    dst.mux(packet)
            for packet in encoder.encode(None):
                dst.mux(packet)
        packets = []
        frames = 0
        with av.open(str(path)) as src:
            for p in src.demux(audio=0):
                if p.size:
                    packets.append(dict(offset=p.pos, size=p.size, count=p.duration,
                                        digest=list(hashlib.sha256(bytes(p)).digest())))
                    frames += p.duration
        if not frames or (region and not 0 <= region[0] < region[1] <= frames):
            raise ValueError("empty clip or invalid loop")
        with path.open("rb") as f:
            sha = hashlib.file_digest(f, "sha256").hexdigest()
        file = sha + ".flac"
        meta = dict(version=1, id=name, generation=generation, file=file, sha256=sha,
                    frames=frames, rate=RATE, channels=channels, bits=24, region=region,
                    mode=mode or ("resident" if frames <= 5 * RATE else "stream"),
                    packets=packets)
        if not (output / file).exists():
            os.replace(path, output / file)
        manifest = Path(temp) / "asset.json"
        manifest.write_text(json.dumps(meta, separators=(",", ":")), encoding="utf-8")
        os.replace(manifest, output / (name + ".json"))
        return meta


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("name")
    p.add_argument("--mode", choices=["resident", "stream", "compressed"])
    p.add_argument("--region", type=int, nargs=2)
    p.add_argument("--generation", type=int, default=1)
    cook(**vars(p.parse_args()))
