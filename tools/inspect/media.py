"""Capture a fixed tick range of a Valley playthrough. No output files by default."""
import argparse
import base64
import io
import json
import wave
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
MAX_DOCUMENT = 2 * 1024 * 1024


def valid_interval(ticks, fps, *, still=False):
    return (type(ticks) is int and type(fps) is int and fps in (15, 30)
            and (0 if still else 1) <= ticks <= MAX_TICKS and ticks % (HZ // fps) == 0)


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


def data_url(mime, data):
    return f"data:{mime};base64," + base64.b64encode(data).decode("ascii")


def jpeg(frame):
    encoder = av.CodecContext.create("mjpeg", "w")
    encoder.width, encoder.height = SIZE
    encoder.pix_fmt = "yuvj444p"
    encoder.time_base = Fraction(1, 1)
    frame = frame.reformat(format=encoder.pix_fmt)
    frame.pts = 0
    return data_url("image/jpeg", bytes(encoder.encode(frame)[0]))


def present(clip, view, pictures):
    """Return only data the recipient can consume. Never stage raw frames on disk."""
    if view not in ("mp4", "frames") or not 1 <= pictures <= 12:
        raise ValueError("invalid preview format")
    if not clip.count:
        pixels = np.frombuffer(clip.samples[0].rgb, np.uint8).reshape(SIZE[1], SIZE[0], 3)
        return {"image": jpeg(av.VideoFrame.from_ndarray(pixels, format="rgb24"))}
    movie = clip.encode()
    if view == "mp4":
        return {"video": data_url("video/mp4", movie)}
    selected = {clip.count - 1} if pictures == 1 else {
        round(i * (clip.count - 1) / (pictures - 1)) for i in range(pictures)
    }
    with av.open(io.BytesIO(movie)) as source:
        frames = [dict(tick=clip.start + (i + 1) * HZ // clip.fps, image=jpeg(frame))
                  for i, frame in enumerate(source.decode(video=0)) if i in selected]
    buf = io.BytesIO()
    with wave.open(buf, "wb") as audio:
        audio.setparams((2, 2, RATE, 0, "NONE", ""))
        for sample in clip.samples:
            audio.writeframesraw(sample.pcm)
    return {"pictures": frames, "sound": data_url("audio/wav", buf.getvalue())}


def export(path, data):
    """Only remove a file that this call created, including on close failure."""
    handle = path.open("xb")
    try:
        with handle:
            if handle.write(data) != len(data):
                raise OSError("short write")
    except BaseException:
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
        if not valid_interval(ticks, fps, still=True):
            raise ValueError("use 15/30 fps, 0..300 ticks and an integral frame count")
        start = self.tick
        request = dict(action="sequence", ticks=ticks, fps=fps)
        count = max(1, ticks * fps // HZ)
        job = self.capture_job(request, "recorded", 135 + count * 3)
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
    if not valid_interval(args.ticks, args.fps) or args.start < 0:
        parser.error("invalid tick interval")
    if args.output and (args.output.suffix.lower() != ".mp4" or args.output.exists()):
        parser.error("choose an unused MP4 path")
    if args.tape and args.tape.stat().st_size > MAX_DOCUMENT:
        parser.error("input document exceeds 2 MiB")
    tape = json.loads(args.tape.read_text(encoding="utf8")) if args.tape else None
    if isinstance(tape, dict) and "tape" in tape:
        tape = tape["tape"]
    if args.tape and (not isinstance(tape, dict) or type(tape.get("ticks")) is not int
                      or not isinstance(tape.get("events"), list)
                      or args.start + args.ticks > tape["ticks"]):
        parser.error("invalid recording or interval beyond the last recorded tick")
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
