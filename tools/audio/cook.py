"""Cook audio into a portable FLAC plus a frame index. Publish the JSON last."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import av

RATE = 48000


def cook(source, output, name, mode=None, region=None, generation=None):
    output.mkdir(parents=True, exist_ok=True)
    if not name or not all(c.isalnum() or c in "-_" for c in name):
        raise ValueError("expected an asset name")
    if generation is not None and not 1 <= generation < 2**64:
        raise ValueError("invalid generation")
    destination = output / (name + ".json")
    previous = json.loads(destination.read_bytes()) if destination.exists() else None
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
        if previous:
            old = previous["generation"]
            same = dict(meta, generation=old) == previous
            if generation is None:
                meta["generation"] = old + int(not same)
            elif generation < old or generation == old and not same:
                raise ValueError("stale generation")
        elif generation is None:
            meta["generation"] = 1
        if (output / file).exists():
            with (output / file).open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != sha:
                    raise ValueError("corrupt existing FLAC")
        else:
            os.replace(path, output / file)
        manifest = Path(temp) / "asset.json"
        manifest.write_text(json.dumps(meta, separators=(",", ":")), encoding="utf-8")
        os.replace(manifest, destination)
        return meta


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("name")
    p.add_argument("--mode", choices=["resident", "stream", "compressed"])
    p.add_argument("--region", type=int, nargs=2)
    p.add_argument("--generation", type=int)
    cook(**vars(p.parse_args()))
