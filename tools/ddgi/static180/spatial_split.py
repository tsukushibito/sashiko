"""Cross camera interpolation with ray-hit interpolation using the same two ray budgets."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from spatial_compare import (CLIP, EVIDENCE, FRAMES, OUT as PRIOR, RUN, SHAPE, WEIGHTS, Region,
                             capture, digest, encode, gpu, movie, phase, prepare_checkpoint, score, write_json)
from run import DEFAULT_FIXTURE, fixture_digest
from spatial_probe_effects import measure


OUT = RUN / "spatial-split"
FOLDERS = {"original": RUN / "ea-persistent", "screen": RUN / "ea-spatial-screen",
           "feedback": RUN / "ea-spatial-feedback", "both": RUN / "ea-spatial-strong"}


def check_programs():
    programs = {}
    for mode, folder in FOLDERS.items():
        private = folder / "src/crates/sashiko-renderer"
        programs[mode] = (
            json.loads((private / "src/shader_assets/digests.json").read_bytes()),
            digest(private / "shaders/ddgi/tracked-metrics-trace.spv"),
            digest(private / "shaders/ddgi/tracked-blend.spv"),
        )
    orig, screen, feedback, both = (programs[k] for k in FOLDERS)
    assert orig[0] == feedback[0] and screen[0] == both[0] and orig[0] != screen[0]
    assert orig[1] == screen[1] and feedback[1] == both[1] and orig[1] != feedback[1]
    assert len({p[2] for p in programs.values()}) == 1


def effects(series, refs, coords):
    # Paired differences of the actual output, before taking absolute errors to Cycles.
    base, camera, bounce, both = (series[k][-60:].mean(0) for k in FOLDERS)
    deltas = {"screen_only_minus_original": camera-base, "feedback_only_minus_original": bounce-base,
              "interaction": both-camera-bounce+base, "both_minus_original": both-base}
    result = {}
    for k, v in deltas.items():
        result[k] = dict(mean_signed=float(v.mean()), mean_absolute=float(abs(v).mean()),
                         relative_to_cycles_examples={f"{y},{x}": float((v/refs.mean(0))[(coords == (y,x)).all(1)].item())
                                                      for y, x in ((13,34), (30,16))})
    bright = {k: (s[300:].reshape(5, 60, -1).mean(1) > 1.1*refs.max(0)).all(0) for k, s in series.items()}
    new = bright["both"] & ~bright["original"]
    result["new_persistent_bright_blocks"] = dict(
        total=int(new.sum()), screen_alone=int((new & bright["screen"] & ~bright["feedback"]).sum()),
        feedback_alone=int((new & bright["feedback"] & ~bright["screen"]).sum()),
        either_alone=int((new & bright["screen"] & bright["feedback"]).sum()),
        requires_both=int((new & ~bright["screen"] & ~bright["feedback"]).sum()),
        no_longer_bright=int((~bright["both"] & bright["original"]).sum()))
    return result


def frozen_check(saved, index, region, mask, series):
    # Both private readers skip all updates and draw in the ordinary indirect view.
    # Draw each terminal history twice, even for the two controls from the previous run.
    for history, original_screen, strong_screen in (("screen", "original", "screen"), ("feedback", "feedback", "both")):
        for reader, expected in (("feedback", original_screen), ("screen", strong_screen)):
            folder = FOLDERS[reader]
            with gpu.renderer(73, saved / history, executable=folder / "capture.exe",
                              taps=folder if reader == "screen" else False, validate=True) as render:
                _, _, hdr = render(index, 4096 | 2)
            values = region.means(hdr[:, :, :3].astype("f4") @ WEIGHTS)[mask]
            np.testing.assert_array_equal(values, series[expected][-1])


def main():
    OUT.mkdir(exist_ok=True)
    check_programs()
    prior = json.loads((EVIDENCE / "sponza-ddgi-spatial-weights.json").read_bytes())
    archive = EVIDENCE / "sponza-ddgi-selection-windows.npz"
    assert digest(archive) == prior["cycles_reference"] and fixture_digest(DEFAULT_FIXTURE) == prior["fixture"]
    exes = {k: digest(v / "capture.exe") for k, v in FOLDERS.items()}
    assert exes["original"] == prior["executables"]["original"] and exes["both"] == prior["executables"]["strong"]
    with np.load(archive) as data:
        coords, refs = data["block_yx"], data["refs"]
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    dark = dict(np.load(sun / "dark/reference.npz"))
    region = Region(np.load(sun / "geometry.npz")["mask"])
    mask = np.zeros_like(region.keep)
    mask[tuple(coords.T)] = True
    np.testing.assert_array_equal(np.argwhere(mask), coords)
    groups = {"all": np.ones(len(coords), bool)}
    result = dict(seed=73, frames=FRAMES, cycles_reference=digest(archive), executables=exes)
    first = int(dark["index"])+1
    with TemporaryDirectory(dir=OUT) as tmp:
        work = Path(tmp)
        warm = work / "warm"
        warm.mkdir()
        prepare_checkpoint(RUN / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "initial", True)
        _, signature, _, _ = phase(FOLDERS["original"] / "capture.exe", work / "initial", warm, first, True, False, dark)
        assert signature == json.loads((FOLDERS["original"] / "comparison.json").read_bytes())["gallery"]["ray_count_hashes"]["dark"]
        for budget in ("low", "high"):
            series, codes, panels = {}, {}, {}
            saved = work / budget
            for mode, source in (("original", "original"), ("both", "strong")):
                with np.load(PRIOR / f"{budget}-{source}.npz") as a:
                    np.testing.assert_array_equal(a["block_yx"], coords)
                    series[mode], codes[mode] = a["linear"], a["tail_codes"]
            for mode in ("screen", "feedback"):
                print(budget, mode, flush=True)
                terminal = saved / mode
                terminal.mkdir(parents=True)
                folder = FOLDERS[mode]
                if budget == "low":
                    panels[mode] = np.memmap(work / f"{mode}.rgb", "u1", "w+", shape=(len(CLIP), *SHAPE, 3))
                series[mode], codes[mode] = capture(folder, budget, warm, first+600, dark, region, mask,
                                                     panels.get(mode), prior[budget]["ray_hash"],
                                                     assets=folder if mode == "screen" else False, save=terminal)
                np.savez_compressed(OUT / f"{budget}-{mode}.npz", linear=series[mode],
                                    tail_codes=codes[mode], block_yx=coords)
            frozen_check(saved, first+1199, region, mask, series)
            baseline = series["original"][-60:].mean(0)
            summary = {mode: score(series[mode], codes[mode], refs, coords, groups, baseline) for mode in FOLDERS}
            for mode, source in (("original", "original"), ("both", "strong")):
                assert all(v == prior[budget][source][k] for k, v in summary[mode].items())
            result[budget] = dict(rays_per_probe=prior[budget]["rays_per_probe"], ray_hash=prior[budget]["ray_hash"],
                                  frozen_matches=4, modes=summary, changes=effects(series, refs, coords))
            if panels:
                result[budget]["camera_probe_effects_frame_600"] = measure(
                    saved / "screen", work / "native", first+1199, coords, series["original"][-1], series["screen"][-1])
                path = work / "gallery-screen-vs-feedback.mp4"
                encode(path, movie(panels), len(CLIP))
                path.replace(OUT / path.name)
                panels.clear()
    write_json(OUT / "comparison.json", result)


if __name__ == "__main__":
    main()
