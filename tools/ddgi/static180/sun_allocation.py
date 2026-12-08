"""Blind sun-on screening and subsequent sun-off confirmation for the selected mode."""

import argparse
import json

import numpy as np

from curve_movies import checked_inputs
from decay_screen import blind_order
from natural_movies import HISTORIES, capture
from run import OUT, VIEWS, digest, write_json
from initial_alpha import EVENT

BASE = OUT.parent / "sun-allocation"
FRAMES = 3600
MODES = ["native", "guided", "distance"]


def ray_counts(folder):
    chunks = []
    start = EVENT
    last = EVENT + FRAMES
    while start < last:
        end = min(start + 180 - start % 180, last)
        ring = np.fromfile(folder / f"counts-{end-1}.bin", "<u4").reshape(180, 16)
        chunks.append(ring[np.arange(start, end) % 180, 9:16])
        start = end
    costs = np.concatenate(chunks)
    if not (costs[:, 0] > 0).all():
        raise ValueError(f"missing classification counts in {folder}")
    return costs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--off",
        type=int,
        choices=(1, 2, 3),
        metavar="GALLERY_PANEL",
        help="confirm this gallery panel after saving both views' accepted panel numbers",
    )
    args = parser.parse_args()
    from sun_allocation_review import compose, observation_report

    exe = BASE / "capture.exe"
    provenance = checked_inputs(HISTORIES, exe)
    root = BASE / ("screen-" + provenance["binary"][:12])
    step = "off" if args.off else "on"
    candidate = None
    if args.off:
        screen = root / "on"
        ratings = json.loads((screen / "ratings.json").read_bytes())
        mapping = json.loads((screen / "private-key.json").read_bytes())
        candidate = mapping["gallery"][args.off - 1]
        for view in VIEWS:
            if ratings[view]["mp4"] != digest(screen / "clips" / f"{view}-on.mp4"):
                raise ValueError(f"rating does not match the screened {view} video")
            if mapping[view].index(candidate) + 1 not in ratings[view]["accepted"]:
                raise ValueError("candidate must pass both blind sun-on screens")
        if candidate == "native":
            raise ValueError("selected panel is the existing baseline")
    round_dir = root / (f"off-{candidate}" if args.off else "on")
    round_dir.mkdir(parents=True, exist_ok=True)
    modes = ["native", candidate] if args.off else MODES
    order = blind_order(round_dir, {v: modes for v in VIEWS})
    manifest = round_dir / "inputs.json"
    # The legacy checkpoint validator includes tuples in its returned manifest.
    recorded_inputs = json.loads(json.dumps(provenance))
    if manifest.exists() and json.loads(manifest.read_bytes()) != recorded_inputs:
        raise ValueError("checkpoint or capture binary changed within round")
    write_json(manifest, provenance)
    for view in VIEWS:
        before = HISTORIES / f"{view}-{'lit' if args.off else 'dark'}"
        after = HISTORIES / f"{view}-{'dark' if args.off else 'lit'}"
        folders = {}
        for mode in modes:
            folder = root / f"{view}-{step}-{mode}"
            folder.mkdir(exist_ok=True)
            folders[mode] = folder
            if mode != "native":
                target = np.column_stack(
                    (reference.sum(axis=1), reference[:, 2])
                ).astype("<u4")
                target.tofile(folder / "targets.bin")
            capture(
                exe,
                folder,
                view,
                "alpha-" + step,
                before,
                1,
                SUN_ALLOCATION=str(MODES.index(mode)),
                SUN_TARGET_DIGEST=(
                    digest(folder / "targets.bin") if mode != "native" else ""
                ),
            )
            costs = ray_counts(folder)
            if mode == "native":
                reference = costs
            totals = costs.sum(axis=1, dtype=np.int64)
            delta = totals - reference.sum(axis=1, dtype=np.int64)
            budget = dict(
                mean=float(totals.mean()),
                mean_difference=float(delta.mean()),
                first_second=int(totals[:60].sum()),
                first_second_difference=int(delta[:60].sum()),
                frame_categories=costs.tolist(),
                blocks16=[int(totals[i : i + 16].sum()) for i in range(0, FRAMES, 16)],
                differences16=[
                    int(delta[i : i + 16].sum()) for i in range(0, FRAMES, 16)
                ],
            )
            write_json(folder / "budget.json", budget)
            if abs(delta.mean()) > totals.mean() * 0.001:
                raise ValueError(
                    f"mean actual ray budget differs by more than 0.1%: {folder}"
                )
            observation_report(view, folder)
        compose(round_dir, view, step, before, after, [folders[m] for m in order[view]])
    print(f"Verified clips: {round_dir / 'clips'}", flush=True)


if __name__ == "__main__":
    main()
