"""Check production, editing and export. --device also exercises Tk and native playback."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import av

from demo import generate


def exported(path):
    with av.open(str(path)) as src:
        stream = src.streams.audio[0]
        assert stream.codec_context.name == "pcm_s24le"
        assert stream.codec_context.channels == 2 and stream.rate == 48000
        assert sum(frame.samples for frame in src.decode(stream)) == 24000


def offline(executable, folder):
    path = str(folder / "tone.json")
    out = folder / "range.wav"
    requests = [
        dict(op="wave", path=path),
        dict(op="export", path=path, out=str(out), speed=2, pitch=-7,
             edit=dict(start=0, end=48000, fade_in=480, fade_out=480)),
        dict(op="verify", path=path, speed=0),
        dict(op="mix", levels=[{}, {"mute": True}] + [{} for _ in range(6)]),
        dict(op="verify", path=path),
    ]
    result = subprocess.run([executable], text=True, encoding="utf-8",
                            input="".join(json.dumps(q) + "\n" for q in requests),
                            capture_output=True, timeout=60, check=True)
    wave, cut, failed, mixed, muted = map(json.loads, result.stdout.splitlines())
    assert wave["result"]["frames"] == 288000 and max(wave["result"]["wave"]) > .1
    assert cut["result"]["samples"] == 24000
    assert "error" in failed and mixed["result"] and max(muted["result"]["wave"]) == 0
    exported(out)


def playback(executable, folder):
    import tkinter as tk
    from unittest.mock import patch
    sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools/sashiko-editor"))
    from audio import Studio
    root = tk.Tk()
    root.withdraw()
    try:
        app = Studio(root, folder, executable)
        app.window.withdraw()
        app.assets.selection_set(app.paths.index(folder / "tone.json"))
        app.select()
        assert app.waveform.frames == 288000 and len(app.waveform.samples) == 1024
        # A temporary parse failure should keep the previous selection and recover on save.
        saved = app.document
        saved.path.write_bytes(b"{")
        os.utime(saved.path, ns=(saved.stamp, saved.stamp - 2_000_000_000))
        with patch("tkinter.messagebox.showerror") as dialog:
            app.check_reload()
            app.check_reload()
            dialog.assert_called_once()
            assert app.document is saved
        saved.path.write_bytes(saved.original)
        app.check_reload()
        assert app.document is not saved and app.document.meta == saved.meta
        app.mixer.controls[1][0].set(-36)
        app.mix()
        app.play()
        time.sleep(.35)
        report = app.client.call("audio")
        assert report["stats"]["clock"] > 0 and report["peaks"][1] > 0
        app.pause()
        app.pause()
        first = report["voices"][0]["clip"]
        app.waveform.values["Out"].set(48000)
        app.region()
        time.sleep(.25)
        after = app.client.call("audio")
        assert after["voices"][0]["clip"] != first
        assert json.loads(app.document.original)["region"] == [0, 48000]
        app.waveform.trim.set(True)
        app.waveform.values["Speed"].set(2)
        app.waveform.values["Pitch (st)"].set(-7)
        app.configure()
        time.sleep(.25)
        app.stop()
        app.save()
        out = folder / "preview.wav"
        app.client.call("export", path=str(app.document.path), out=str(out), **app.waveform.options())
        exported(out)
        print("Preview", report["stats"], "peak", report["peaks"][1])
        app.close()
    finally:
        root.destroy()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--device", action="store_true")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.work) as temp:
        folder = Path(temp)
        generate(folder, False)
        offline(args.executable.resolve(), folder)
        if args.device:
            playback(args.executable.resolve(), folder)
        print("Studio checks passed")
