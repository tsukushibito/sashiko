"""Tick-aligned picture and audio reference for offline verification."""
import base64
import io
import wave
from dataclasses import dataclass
from fractions import Fraction

import av
import numpy as np

from transport import Session

HZ = 60
RATE = 48_000
PER_TICK = RATE // HZ
SIZE = (640, 360)
MAX_TICKS = 300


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


class MediaSession(Session):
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
