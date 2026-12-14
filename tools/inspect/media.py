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
RATE = 48_000
PER_TICK = RATE // HZ
SIZE = (640, 360)
MAX_TICKS = 300


@dataclass(frozen=True)
class Sample:
    tick: int
    frame: int
    rgb: bytes
    pcm: bytes
    clipped: int


@dataclass(frozen=True)
class Clip:
    start: int
    fps: int
    samples: tuple[Sample, ...]

    @property
    def end(self):
        return self.samples[-1].tick

    def __post_init__(self):
        if (not self.samples or self.fps not in (15, 30) or self.start < 0
                or not 0 <= self.end - self.start <= MAX_TICKS):
            raise ValueError("invalid clip")
        previous, tag = self.start, -1
        for sample in self.samples:
            stride = sample.tick - previous
            if ((stride not in (2, 4) or stride % (HZ // self.fps))
                    and not (stride == 0 and len(self.samples) == 1)):
                raise ValueError("invalid video interval")
            if (len(sample.pcm) != 4 * PER_TICK * stride or sample.frame <= tag
                    or len(sample.rgb) != 3 * SIZE[0] * SIZE[1]):
                raise ValueError("incomplete or out-of-order media")
            previous, tag = sample.tick, sample.frame

    @property
    def count(self):
        return (self.end - self.start) * self.fps // HZ

    def levels(self):
        """Digital full scale is 1.0. Report pre-quantization clipping separately."""
        data = np.frombuffer(b"".join(s.pcm for s in self.samples), "<i2").astype(np.float64)
        data /= 32768
        return dict(rate=RATE, samples=len(data)//2,
                    peak=float(np.abs(data).max(initial=0)),
                    rms=float(np.sqrt(np.mean(data**2))) if data.size else 0.,
                    clipped=sum(s.clipped for s in self.samples))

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
            audio = mux.add_stream("alac", rate=RATE)
            audio.layout = "stereo"
            audio.format = "s16p"
            cursor = self.start
            for sample in self.samples:
                pixels = np.frombuffer(sample.rgb, np.uint8).reshape(SIZE[1], SIZE[0], 3)
                # At a 15 -> 30 fps boundary hold the longer image for two
                # frames. The audio interval is encoded exactly once.
                for t in range(cursor, sample.tick, HZ // self.fps):
                    frame = av.VideoFrame.from_ndarray(pixels, format="rgb24")
                    frame.pts = (t - self.start) * self.fps // HZ
                    frame.time_base = Fraction(1, self.fps)
                    mux.mux(video.encode(frame))
                pcm = np.frombuffer(sample.pcm, "<i2").reshape(-1, 2)
                block = av.AudioFrame.from_ndarray(np.ascontiguousarray(pcm.T, dtype=np.int16),
                                                   format="s16p", layout="stereo")
                block.pts = (cursor - self.start) * PER_TICK
                cursor = sample.tick
                block.sample_rate = RATE
                block.time_base = Fraction(1, RATE)
                mux.mux(audio.encode(block))
            mux.mux(video.encode())
            mux.mux(audio.encode())
        data = output.getvalue()
        with av.open(io.BytesIO(data)) as container:
            pts = [f.pts * f.time_base for f in container.decode(video=0)]
        if pts != [Fraction(i, self.fps) for i in range(self.count)]:
            raise ValueError("encoded video has missing or mistimed frames")
        raw = b"".join(s.pcm for s in self.samples)
        offset = 0
        with av.open(io.BytesIO(data)) as container:
            for block in container.decode(audio=0):
                if (block.sample_rate != RATE or block.pts * block.time_base != Fraction(offset, RATE)
                        or block.layout.name != "stereo"):
                    raise ValueError("mistimed audio")
                decoded = block.to_ndarray().T.astype("<i2", copy=False).tobytes()
                if decoded != raw[offset * 4:(offset + block.samples) * 4]:
                    raise ValueError("audio round trip changed the mix")
                offset += block.samples
        if offset != (self.end - self.start) * PER_TICK:
            raise ValueError("audio duration disagrees with input ticks")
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
    def __init__(self, binary, assets, *, vulkan=False, wait_scene=True, mute=False):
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
        pcm = base64.b64decode(packet["pcm_s16le"], validate=True)
        if (int(packet["id"]) != index or tuple(packet["size"]) != SIZE
                or len(rgb) != SIZE[0] * SIZE[1] * 3 or packet["rate"] != RATE
                or len(pcm) not in (0, 8 * PER_TICK, 16 * PER_TICK)
                or not 0 <= packet["clipped"] <= len(pcm) // 2):
            raise ValueError("invalid media packet")
        return Sample(int(packet["tick"]), int(packet["frame"]), rgb, pcm, packet["clipped"])

    def rewind(self, start, end, *, trace=False):
        """Fetch an already observed interval, leaving input and audio clocks untouched."""
        manifest = self.call("media.clip", start=start, end=end, trace=trace)
        if not 0 < len(manifest["frames"]) <= MAX_TICKS // 2:
            raise ValueError("invalid clip length")
        clip = Clip(start, manifest["fps"], tuple(self.frame(int(i)) for i in manifest["frames"]))
        if clip.end != end or (int(manifest["start"]), int(manifest["end"])) != (start, end):
            raise ValueError("unexpected clip bounds")
        if not trace and ("events" in manifest or "inputs" in manifest):
            raise ValueError("unexpected trace")
        return clip, manifest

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
        clip = Clip(start, fps, samples)
        if clip.end != self.tick or (ticks and clip.count != len(samples)):
            raise ValueError("unexpected sample intervals")
        return clip


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--tape", type=Path, help="input.stop tape, starting from the title")
    parser.add_argument("--start", type=int, default=0)
    parser.add_argument("--ticks", type=int, default=120)
    parser.add_argument("--fps", type=int, choices=(15, 30), default=15)
    parser.add_argument("--vulkan", action="store_true")
    parser.add_argument("--mute", action="store_true", help="capture a silent audio track")
    parser.add_argument("--immediate", action="store_true", help="include scenery while loading")
    parser.add_argument("--output", type=Path, help="explicitly keep one new MP4")
    args = parser.parse_args()
    if not 0 < args.ticks <= MAX_TICKS or args.ticks % (HZ // args.fps) or args.start < 0:
        parser.error("invalid tick interval")
    if args.output and (args.output.suffix.lower() != ".mp4" or args.output.exists()):
        parser.error("choose an unused MP4 path")
    if args.tape and args.tape.stat().st_size > 2 * 1024 * 1024:
        parser.error("input document exceeds 2 MiB")
    tape = json.loads(args.tape.read_text(encoding="utf8")) if args.tape else None
    if tape is not None and "tape" in tape:
        tape = tape["tape"]
    if tape is not None and args.start + args.ticks > tape["ticks"]:
        parser.error("range exceeds the input tape")
    with MediaSession(args.binary, args.assets, vulkan=args.vulkan,
                      wait_scene=not args.immediate, mute=args.mute) as game:
        game.connect(inspect=False)
        if tape is not None:
            game.replay(tape)
        game.step(args.start)
        clip = game.capture(args.ticks, args.fps)
    data = clip.encode()
    if args.output:
        export(args.output, data)
    print(json.dumps(dict(start=clip.start, end=clip.end, fps=clip.fps,
                          frames=len(clip.samples), bytes=len(data), saved=bool(args.output),
                          audio=clip.levels())))


if __name__ == "__main__":
    main()
