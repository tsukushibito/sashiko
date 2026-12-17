"""Compare recorded views in sRGB byte space and package failures for inspection."""

import argparse
from collections import Counter
import json
from pathlib import Path
import shutil
import sys

import numpy as np
from PIL import Image


def write(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False), encoding="utf-8")


def artifact(root, relative):
    path = (root / relative).resolve()
    if not path.is_relative_to(root.resolve()):
        raise ValueError(f"artifact outside report: {relative}")
    return path


def images(source, tick):
    if source.is_file():
        return {("main", "sdr", 0, 0): (source, {"frame": "0", "tick": "0"})}
    m = json.loads((source / "manifest.json").read_bytes())
    if m["version"] != 1 or m["outcome"]["state"] not in ("partial", "complete"):
        raise ValueError(f"unavailable capture: {source}")
    result = {}
    occurrences = Counter()
    for frame in m["frames"]:
        key = (frame["view"], frame["stage"], int(frame["tick"]))
        if tick is not None and key[2] != tick:
            continue
        role = f"frame_{int(frame['frame']):06d}"
        if role not in m["files"] and len(m["frames"]) == 1:
            role = "image"
        path = artifact(source, m["files"][role])
        result[key + (occurrences[key],)] = (path, frame)
        occurrences[key] += 1
    return result


def copy_report(source, target):
    if not source.is_dir():
        return
    target.mkdir()
    manifest = source / "manifest.json"
    shutil.copyfile(manifest, target / manifest.name)
    for relative in set(json.loads(manifest.read_bytes())["files"].values()):
        src = artifact(source, relative)
        dst = artifact(target, relative)
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dst)


def compare(baseline, candidate, output, channel=0, fraction=0.0, tick=None):
    if not 0 <= channel <= 255 or not 0 <= fraction <= 1:
        raise ValueError("channel tolerance must be 0..255 and pixel fraction 0..1")
    expected, actual = images(baseline, tick), images(candidate, tick)
    if not expected and not actual:
        raise ValueError("no comparable still frames at the requested tick")
    output.mkdir(parents=True, exist_ok=False)
    report = {
        "space": "sRGB byte channels including alpha",
        "channel_tolerance": channel,
        "allowed_changed_fraction": fraction,
        "frames": [],
        "passed": True,
    }
    for index, key in enumerate(sorted(expected.keys() | actual.keys())):
        row = {"view": key[0], "stage": key[1], "tick": key[2], "occurrence": key[3]}
        report["frames"].append(row)
        first, second = expected.get(key), actual.get(key)
        diff = None
        if first is None or second is None:
            row.update(
                passed=False, reason="missing baseline" if first is None else "missing candidate"
            )
        else:
            row.update(baseline_frame=first[1]["frame"], candidate_frame=second[1]["frame"])
            with Image.open(first[0]) as a, Image.open(second[0]) as b:
                if a.size != b.size:
                    row.update(
                        passed=False,
                        reason="extent mismatch",
                        baseline_size=a.size,
                        candidate_size=b.size,
                    )
                else:
                    delta = np.abs(
                        np.asarray(a.convert("RGBA"), dtype=np.int16)
                        - np.asarray(b.convert("RGBA"), dtype=np.int16)
                    )
                    pixel = delta.max(axis=2)
                    changed = int(np.count_nonzero(pixel > channel))
                    row.update(
                        changed=changed,
                        pixels=pixel.size,
                        max_error=int(pixel.max()),
                        passed=bool(changed <= fraction * pixel.size),
                    )
                    if not row["passed"]:
                        diff = Image.fromarray(np.minimum(pixel * 8, 255).astype("uint8"))
        if not row["passed"]:
            report["passed"] = False
            directory = output / f"frame-{index:06d}"
            directory.mkdir()
            for item, name in ((first, "baseline"), (second, "candidate")):
                if item:
                    with Image.open(item[0]) as image:
                        image.save(directory / (name + ".png"))
                    row[name] = f"{directory.name}/{name}.png"
            if diff is not None:
                diff.save(directory / "diff.png")
                row["diff"] = f"{directory.name}/diff.png"
    if not report["passed"]:
        for name, src in (("baseline", baseline), ("candidate", candidate)):
            if src.is_dir():
                copy_report(src, output / name)
                report[name + "_report"] = name + "/manifest.json"
    write(output / "comparison.json", report)
    return report["passed"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    cmp = sub.add_parser("compare")
    for name in ("baseline", "candidate", "output"):
        cmp.add_argument(name, type=Path)
    cmp.add_argument("--channel-tolerance", type=int, default=0)
    cmp.add_argument("--changed-fraction", type=float, default=0.0)
    cmp.add_argument("--tick", type=int)
    args = parser.parse_args()
    if not compare(
        args.baseline,
        args.candidate,
        args.output,
        args.channel_tolerance,
        args.changed_fraction,
        args.tick,
    ):
        print(f"visual regression: {args.output/'comparison.json'}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
