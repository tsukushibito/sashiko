"""Pack a registered Terrain Lab dolly, optionally in a full-resolution A/B pair."""
import argparse
import json
from pathlib import Path


def route(directory):
    with (directory / "survey.ndjson").open(encoding="utf-8") as file:
        header = json.loads(next(file))
        if header["camera"] != "RavinePass" or header["display_hz"] != 60:
            raise ValueError(f"{directory} needs a 60 Hz ravine-pass survey")
        poses = []
        for number, line in enumerate(file, 1):
            row = json.loads(line)
            if row["n"] != number or not (directory / f"{number:03}.png").is_file():
                raise ValueError(f"missing frame {number} in {directory}")
            poses.append([row[k] for k in ("tick", "eye", "yaw", "pitch", "sun", "rain", "ev")])
        if len(poses) != 241:
            raise ValueError("expected the dry pass with --all-frames")
        return header["extent"], poses


def main():
    import av
    import cv2
    import numpy as np

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("left", type=Path)
    parser.add_argument("right", type=Path, nargs="?")
    args = parser.parse_args()
    dirs = [args.left]
    registered = route(args.left)
    if args.right:
        if route(args.right) != registered:
            raise ValueError("different camera, exposure, time, weather or resolution")
        dirs.append(args.right)
    (width, height), frames = registered
    with args.output.open("xb") as file, av.open(file, "w", format="mp4") as movie:
        video = movie.add_stream("libx264", rate=60)
        video.width, video.height = width * len(dirs), height
        video.pix_fmt = "yuv420p"
        video.options = {"preset": "medium", "crf": "15", "threads": "5"}
        cv2.setNumThreads(1)
        for n in range(1, len(frames) + 1):
            parts = [cv2.imread(str(d / f"{n:03}.png")) for d in dirs]
            if any(im is None or im.shape != (height, width, 3) for im in parts):
                raise ValueError(f"invalid image at {n}")
            frame = av.VideoFrame.from_ndarray(np.hstack(parts), format="bgr24")
            frame.pts = n - 1
            for packet in video.encode(frame):
                movie.mux(packet)
        for packet in video.encode():
            movie.mux(packet)
    with av.open(str(args.output)) as movie:
        if sum(1 for _ in movie.decode(video=0)) != len(frames):
            raise ValueError("incomplete movie")


if __name__ == "__main__":
    main()
