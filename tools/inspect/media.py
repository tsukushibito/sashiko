"""Capture a fixed tick range of a Valley playthrough. No output files by default."""
import argparse
import base64
import io
import json
import time
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path

import av
import numpy as np

from valley import Valley

HZ = 60
SIZE = (640, 360)
MAX_TICKS = 300


@dataclass(frozen=True)
class Sample:
    tick: int
    frame: int
    rgb: bytes


@dataclass(frozen=True)
class Clip:
    start: int
    fps: int
    samples: tuple[Sample, ...]

    @property
    def end(self):
        return self.samples[-1].tick

    def encode(self):
        """Mux and verify in memory, including every presentation timestamp."""
        if self.start == self.end:
            raise ValueError("a still has no duration")
        output = io.BytesIO()
        with av.open(output, "w", format="mp4") as mux:
            video = mux.add_stream("libx264", rate=self.fps)
            video.width, video.height = SIZE
            video.pix_fmt = "yuv420p"
            video.options = {"crf": "18", "preset": "veryfast", "bf": "0"}
            for i, sample in enumerate(self.samples):
                pixels = np.frombuffer(sample.rgb, np.uint8).reshape(SIZE[1], SIZE[0], 3)
                frame = av.VideoFrame.from_ndarray(pixels, format="rgb24")
                frame.pts = i
                frame.time_base = Fraction(1, self.fps)
                mux.mux(video.encode(frame))
            mux.mux(video.encode())
        data = output.getvalue()
        with av.open(io.BytesIO(data)) as container:
            pts = [f.pts * f.time_base for f in container.decode(video=0)]
        if pts != [Fraction(i, self.fps) for i in range(len(self.samples))]:
            raise ValueError("encoded video has missing or mistimed frames")
        return data


def export(path, data):
    """Explicit exports only. Never replace an existing artifact."""
    with path.open("xb") as stream:
        try:
            stream.write(data)
            stream.flush()
        except BaseException:
            stream.close()
            path.unlink(missing_ok=True)
            raise


class MediaSession(Valley):
    def __init__(self, binary, assets, *, vulkan=False, wait_scene=True, mute=True):
        args = ["--qa-media", "--assets", assets, "--small"]
        if mute:
            args.append("--mute")
        if wait_scene:
            args.append("--qa-wait-scene")
        if vulkan:
            args.append("--vulkan")
        super().__init__(binary.resolve(), args)

    def frame(self, index):
        packet = self.call("media.read", frame=index)
        rgb = base64.b64decode(packet["rgb24"], validate=True)
        if (int(packet["id"]) != index or tuple(packet["size"]) != SIZE
                or len(rgb) != SIZE[0] * SIZE[1] * 3):
            raise ValueError("invalid media packet")
        return Sample(int(packet["tick"]), int(packet["frame"]), rgb)

    def capture(self, ticks=0, fps=15):
        """Capture (current, current+ticks]. Zero ticks returns one still."""
        if fps not in (15, 30) or not 0 <= ticks <= MAX_TICKS or ticks % (HZ // fps):
            raise ValueError("use 15/30 fps, 0..300 ticks and an integral frame count")
        start = self.tick
        ticket = self.call("capture", request={"action": "sequence", "ticks": ticks, "fps": fps})
        if int(ticket["requested_tick"]) != start:
            raise RuntimeError("unexpected capture start")
        count = max(1, ticks * fps // HZ)
        deadline = time.monotonic() + 135 + count * 3
        while True:
            job = self.call("job", job=ticket["job"])
            if job["state"] == "recorded":
                break
            if job["state"] not in ("queued", "running"):
                raise RuntimeError(job)
            if time.monotonic() >= deadline:
                raise TimeoutError(ticket)
            time.sleep(0.04)
        if (int(job["end_tick"]), job["frames"], job["fps"]) != (start + ticks, count, fps):
            raise RuntimeError(job)
        self.tick = start + ticks
        samples = tuple(self.frame(int(job["first_frame"]) + i) for i in range(count))
        expected = range(start + HZ // fps, self.tick + 1, HZ // fps) if ticks else [start]
        if [s.tick for s in samples] != list(expected) or any(
                a.frame >= b.frame for a, b in zip(samples, samples[1:])):
            raise ValueError("out-of-order capture")
        return Clip(start, fps, samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--tape", type=Path, help="input.stop tape, starting from the title")
    parser.add_argument("--start", type=int, default=0)
    parser.add_argument("--ticks", type=int, default=120)
    parser.add_argument("--fps", type=int, choices=(15, 30), default=15)
    parser.add_argument("--vulkan", action="store_true")
    parser.add_argument("--immediate", action="store_true", help="include scenery while loading")
    parser.add_argument("--output", type=Path, help="explicitly keep one new MP4")
    args = parser.parse_args()
    if not 0 < args.ticks <= MAX_TICKS or args.ticks % (HZ // args.fps) or args.start < 0:
        parser.error("invalid tick interval")
    if args.output and (args.output.suffix.lower() != ".mp4" or args.output.exists()):
        parser.error("choose an unused MP4 path")
    tape = json.loads(args.tape.read_text(encoding="utf8")) if args.tape else None
    if tape is not None and args.start + args.ticks > tape["ticks"]:
        parser.error("range exceeds the input tape")
    with MediaSession(args.binary, args.assets, vulkan=args.vulkan,
                      wait_scene=not args.immediate) as game:
        game.connect()
        if tape is not None:
            game.replay(tape)
        game.step(args.start)
        clip = game.capture(args.ticks, args.fps)
    data = clip.encode()
    if args.output:
        export(args.output, data)
    print(json.dumps(dict(start=clip.start, end=clip.end, fps=clip.fps,
                          frames=len(clip.samples), bytes=len(data), saved=bool(args.output))))


if __name__ == "__main__":
    main()
