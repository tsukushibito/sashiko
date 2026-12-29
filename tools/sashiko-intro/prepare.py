"""Bake the reviewed Sashiko SVG and sound. Export the runtime frames as MP4."""
import argparse
from fractions import Fraction
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "crates/sashiko/src/intro"
SVG = ROOT / "docs/theme/sashiko-intro.svg"


def geometry():
    # This is the authoring recipe for this particular emblem, not an SVG parser.
    svg = ET.parse(SVG)
    sector = svg.find(".//*[@id='sixth']")
    paths = []

    def visit(element, angle, x, y, color, lag):
        cos, sin = math.cos(angle), math.sin(angle)
        if "transform" in element.attrib:
            transform = element.get("transform")
            if transform.startswith("rotate("):
                angle += math.radians(float(transform[7:-1]))
            else:
                offset = float(re.fullmatch(r"translate\(0 (-[\d.]+)\)", transform)[1])
                x, y = x - sin * offset, y + cos * offset
        color = element.get("stroke", color)
        if element.tag.endswith("path"):
            a, b, direction, length = re.fullmatch(
                r"M([-\d.]+) ([-\d.]+)([vh])([-\d.]+)", element.get("d")
            ).groups()
            def point(t):
                u = float(a) + (t if direction == "h" else 0)
                v = float(b) + (t if direction == "v" else 0)
                return [round(x + cos*u - sin*v, 5), round(y + sin*u + cos*v, 5)]
            start = int(re.search(r"(\d+)ms", element.get("style"))[1])
            paths.append([point(0), point(float(length)), int(color[1:], 16), start + lag])
        for child in element:
            visit(child, angle, x, y, color, lag)

    for use in svg.findall(".//{*}use"):
        lag = int(re.search(r"(\d+)ms", use.get("style"))[1])
        angle = float(use.get("transform", "rotate(0)")[7:-1])
        visit(sector, math.radians(angle), 768, 365, use.get("stroke"), lag)
    letters = [" ".join(p.get("d").split()) for p in svg.find(".//*[@id='wordmark']")]
    if len(paths) != 84 or len(letters) != 7:
        raise ValueError("Update the emblem recipe")
    return json.dumps({"stitches": paths, "letters": letters}, separators=(",", ":")) + "\n"


def movie(path):
    import av
    import numpy as np
    rate = 48000
    info = json.loads((DATA / "sound.json").read_text())
    if info["file"] not in (DATA.parent / "window/startup/sound.rs").read_text():
        raise ValueError("The embedded clip and the export must match")
    with av.open(str(DATA / info["file"])) as source:
        samples = np.concatenate([f.to_ndarray().reshape(-1, 2)
                                  for f in source.decode(audio=0)])
    assert samples.shape == (134400, 2)
    cmd = ["cargo", "run", "--release", "--locked", "-q", "-p", "sashiko",
           "--no-default-features", "--features", "intro", "--example", "intro_frames"]
    with subprocess.Popen(cmd, cwd=ROOT, stdout=subprocess.PIPE) as frames, \
            av.open(str(path), "w", format="mp4", options={"movflags": "+faststart"}) as dst:
        v = dst.add_stream("libx264", rate=60)
        v.width, v.height, v.pix_fmt = 1920, 1080, "yuv420p"
        v.options = {"crf": "14", "preset": "medium"}
        a = dst.add_stream("aac", rate=rate)
        a.layout, a.bit_rate = "stereo", 192000
        for n in range(168):
            pixels = frames.stdout.read(1920*1080*4)
            data = np.frombuffer(pixels, np.uint8).reshape(1080, 1920, 4)
            image = av.VideoFrame.from_ndarray(data, format="bgra")
            image.pts, image.time_base = n, Fraction(1, 60)
            dst.mux(v.encode(image))
            block = np.ascontiguousarray(samples[n*800:(n+1)*800].T)
            pcm = av.AudioFrame.from_ndarray(block, format="s32p", layout="stereo")
            pcm.sample_rate, pcm.pts, pcm.time_base = rate, n*800, Fraction(1, rate)
            dst.mux(a.encode(pcm))
        assert not frames.stdout.read(1) and frames.wait() == 0
        dst.mux(v.encode())
        dst.mux(a.encode())
    with av.open(str(path)) as src:
        pts = [f.pts*f.time_base for f in src.decode(video=0)]
        assert pts == [Fraction(i, 60) for i in range(168)]
    with av.open(str(path)) as src:
        assert src.streams.audio[0].duration == 134400
        assert sum(f.samples for f in src.decode(audio=0)) >= 134400


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bake", action="store_true")
    parser.add_argument("--wav", type=Path)
    parser.add_argument("--movie", type=Path)
    args = parser.parse_args()
    file = DATA / "logo.json"
    if args.bake:
        DATA.mkdir(exist_ok=True)
        file.write_text(geometry(), encoding="ascii")
    elif file.read_text(encoding="ascii") != geometry():
        sys.exit("Rebuild logo.json with --bake")
    if args.wav:
        subprocess.run([sys.executable, "-B", ROOT / "tools/sashiko-audio-studio/cook.py",
                        args.wav, DATA, "sound", "--mode", "resident"], check=True)
        sound_file = json.loads((DATA / "sound.json").read_text())["file"]
        player = DATA.parent / "window/startup/sound.rs"
        if sound_file not in player.read_text():
            sys.exit(f"Update the embedded clip in {player} to {sound_file}, then export.")
    if args.movie:
        movie(args.movie)
