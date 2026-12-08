"""Compare wake rules at equal ray budgets using the ygej sun checkpoints."""

import argparse
from contextlib import ExitStack
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import av
import numpy as np

from ea_hold import (
    DEFAULT_FIXTURE, Region, WEIGHTS, capture, compare_movie, courtyard_fixture, digest, fixture_digest,
    gpu, prepare_checkpoint, steady_accuracy, write_json,
)


def temporal_metrics(movie):
    blocks = []
    with av.open(str(movie)) as video:
        for frame in video.decode(video=0):
            y = frame.to_ndarray(format="rgb24") @ WEIGHTS
            h, w = y.shape
            blocks.append(y.reshape(h // 12, 12, w // 12, 12).mean(axis=(1, 3)))
    if len(blocks) != 420:
        raise ValueError("incomplete ON/OFF capture")
    y = np.stack(blocks)

    def reversals(window):
        rise = (window - np.minimum.accumulate(window, axis=0)).max(axis=0)
        fall = (np.maximum.accumulate(window, axis=0) - window).max(axis=0)
        return int((np.minimum(rise, fall) > 2).sum())

    return dict(
        blocks=y[0].size,
        on_early_reversals=reversals(y[90:120]),
        on_late_reversals=reversals(y[180:240]),
        on_delayed_jump_blocks=int((np.diff(y[29:180], axis=0).max(axis=0) > 2).sum()),
    )


def endpoint_metrics(reference, candidate):
    ref, display_ref = reference
    test, display_test = candidate
    return dict(
        too_dark=int(((test < .5 * ref) & (display_ref - display_test >= 5)).sum()),
        too_bright=int(((ref < .5 * test) & (display_test - display_ref >= 5)).sum()),
        display_mae=float(np.abs(display_test - display_ref).mean()),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sun", type=Path)
    parser.add_argument("directional", type=Path)
    parser.add_argument("courtyard_fixture", type=Path, nargs="?")
    parser.add_argument("--short", type=Path)
    parser.add_argument("--relaxed", type=Path)
    args = parser.parse_args()
    task = gpu.BASE.parent
    out = task / "ea-persistent"
    controls = {
        "EA": args.directional.parent / "capture.exe",
        "Short 0.8": args.short or task / "ea-short/capture.exe",
        "Short 0.4": args.relaxed or task / "ea-short-relaxed/capture.exe",
        "Persistent": out / "capture.exe",
    }
    manifest = json.loads((args.directional / "inputs.json").read_bytes())
    if (digest(controls["EA"]) != manifest["exe"]
            or fixture_digest(DEFAULT_FIXTURE) != manifest["fixture"]):
        raise ValueError("unmatched EA control")
    refs = [dict(np.load(args.sun / phase / "reference.npz")) for phase in ("dark", "lit")]
    region = Region(np.load(args.sun / "geometry.npz")["mask"])
    seed = manifest["seed"]
    result = dict(seed=seed, executables={k: digest(v) for k, v in controls.items()})
    with TemporaryDirectory(dir=out) as work:
        cache = Path(work)
        source = args.directional / "sun-dark"
        initial = cache / "initial"
        prepare_checkpoint(source, initial, True)
        courtyard = args.courtyard_fixture or courtyard_fixture(cache)
        for view, fixture in (("courtyard", courtyard), ("gallery", DEFAULT_FIXTURE)):
            gpu.DEFAULT_FIXTURE = fixture
            panels = controls if view == "courtyard" else ("EA", "Persistent")
            matched = None
            reference = {}
            rows = result[view] = {}
            for label in panels:
                endpoints = {}
                with ExitStack() as stack:
                    row, hashes = capture(
                        controls[label].resolve(), source if label == "EA" else initial,
                        refs, region, view, 600, label, seed, cache, stack,
                        short_display=label != "EA", shaded_endpoints=endpoints,
                    )
                if label == "EA":
                    matched, reference = hashes, endpoints
                elif hashes != matched:
                    raise ValueError("ray counts differ by probe or frame")
                if view == "courtyard":
                    row["vs_ea"] = {p: endpoint_metrics(reference[p], v) for p, v in endpoints.items()}
                row["display"] = temporal_metrics(cache / f"{view}-{label}.mkv")
                rows[label] = row
                print(view, label, row.get("vs_ea"), row["display"], flush=True)
            rows["ray_count_hashes"] = matched
            if view == "gallery":
                rows["high_budget"] = steady_accuracy(cache, region, refs, panels)
            compare_movie(cache, view, out / f"{view}-ea-vs-persistent.mp4", ("EA", "Persistent"))
            write_json(out / "comparison.json", result)


if __name__ == "__main__":
    main()
