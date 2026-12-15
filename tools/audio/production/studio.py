"""Build a self-contained file:// listening room next to the 24-bit masters."""
import base64
import json
from pathlib import Path

import numpy as np
import soundfile as sf

from .dsp import RATE


def build(out):
    here = Path(__file__).parent
    session = json.loads((out / "session.json").read_bytes())
    chunks = out / "preview"
    chunks.mkdir(exist_ok=True)
    index = {}

    def prepare(item, frames, waveform=True):
        # Local browsers do not generally allow fetch() between file: URLs.
        # Load one FLAC at a time as a classic script on demand. The instrument
        # files remain lossless, sample-aligned and independent of an HTTP server.
        source = out / item["file"]
        key = len(index)
        index[item["file"]] = key
        with sf.SoundFile(source) as audio:
            if (len(audio), audio.channels, audio.samplerate) != (frames, 2, RATE):
                raise ValueError(f"session out of sync with {source}")
            if waveform:
                signal = audio.read(dtype="float32")
                width = 1024
                signal = np.pad(signal, ((0, -len(signal) % width), (0, 0)))
                peaks = np.max(np.abs(signal.reshape(width, -1)), axis=1)
                item["wave"] = (peaks * 255 / max(peaks.max(), 1e-6)).round().astype(int).tolist()
        with (chunks / f"{key}.js").open("wb") as target:
            target.write(b'document.currentScript.deliver("')
            target.write(base64.b64encode(source.read_bytes()))
            target.write(b'");\n')

    for item in [*session["songs"], session["fx"]]:
        prepare(item, item["stats"]["frames"])
        for track in item.get("tracks", []):
            prepare(track, item["stats"]["frames"], False)
    fx = session["fx"]
    for name, stats in list(fx["clips"].items()):
        clip = dict(id=name, file=f"effects/{name}.flac", stats=stats,
                    title=fx.get("labels", {}).get(name, name))
        prepare(clip, stats["frames"])
        fx["clips"][name] = clip

    session["audio"] = index
    template = (here / "studio.html").read_text(encoding="utf-8")
    html = template.replace("/*STYLE*/", (here / "studio.css").read_text(encoding="utf-8"))
    scripts = ("playback.js", "display.js", "studio.js")
    html = html.replace("/*PLAYER*/", "\n".join((here / f).read_text(encoding="utf-8") for f in scripts))
    data = json.dumps(session, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    html = html.replace("/*SESSION*/", data.replace("<", "\\u003c"))
    page = out / "index.html"
    page.write_text(html, encoding="utf-8")
    print(page.resolve())
