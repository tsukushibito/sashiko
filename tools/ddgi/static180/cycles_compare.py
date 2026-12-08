"""Score the two 224-ray histories against independent Cycles indirect-only renders."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import zipfile

import numpy as np
from PIL import Image, ImageDraw

from ea_hold import Region, WEIGHTS, digest, display, gpu, prepare_checkpoint, write_json
from history_cause import initialize
from normalization import phase
from run import DEFAULT_FIXTURE, EVIDENCE, ROOT, SHAPE, cv2, fixture_digest


def read_image(image):
    if image is None or image.shape[:2] != SHAPE or not np.isfinite(image).all():
        raise ValueError("invalid linear render")
    return image[:, :, 2::-1].astype("f4")


def cycles(work, gltf, python):
    subprocess.run([python, Path(__file__).with_name("cycles_gallery.py"), gltf,
                    DEFAULT_FIXTURE, work], check=True)
    images = [read_image(cv2.imread(str(work / (label + ".exr")), -1)) for label in ("dark", "lit1", "lit2")]
    # Check camera, illumination and image orientation against the independent combined renders.
    differences = []
    with zipfile.ZipFile(EVIDENCE / "sponza-settled-evidence.zip") as archive:
        refs = [read_image(cv2.imdecode(np.frombuffer(archive.read(f"cycles-gallery-{s}.exr"), "u1"), -1))
                for s in (1, 2)]
        for s, ref in enumerate(refs, 1):
            current, = work.glob(f"lit{s}-combined-*.exr")
            differences.append(float(abs(read_image(cv2.imread(str(current), -1)) - ref).mean()))
    seed_difference = float(abs(refs[0] - refs[1]).mean())
    if max(differences) > 2 * seed_difference:
        raise ValueError(f"combined renders differ from archive: {differences}, seed difference {seed_difference}")
    if np.max(abs(images[0])) > 1e-8:
        raise ValueError("unexpected light with the sun off and the world black")
    return images, dict(combined_mae= differences, archived_seed_mae=seed_difference)


def ddgi(work, root, dark, valid):
    exe = root / "ea-persistent/capture.exe"
    audit = root / "ea-history-cause/capture.exe"
    prior = json.loads((root / "ea-persistent/comparison.json").read_bytes())
    previous = json.loads((root / "display-budget/comparison.json").read_bytes())
    assert digest(exe) == previous["executable"]
    first = int(dark["index"]) + 1
    warm = work / "warm"
    warm.mkdir()
    prepare_checkpoint(root / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "init", True)
    _, signature, _, _ = phase(exe, work / "init", warm, first, True, False, dark)
    assert signature == prior["gallery"]["ray_count_hashes"]["dark"]
    initialize(warm, work / "extended", True)
    initialize(warm, work / "native", False)
    q = valid.astype("u1") * 224
    with gpu.renderer(73, work / "extended", executable=audit, validate=True) as render:
        _, _, hdr = render(first + 599, 2048 | 8 | 2 | 1, q)
        off = hdr[:, :, :3].astype("f4")
    fields = {}
    for name, initial, binary in (("standard", work / "native", gpu.BASE / "capture.exe"),
                                  ("candidate", warm, exe)):
        signature = hashlib.sha256()
        image = np.zeros((*SHAPE, 3), "f8")
        with gpu.renderer(73, initial, executable=binary, validate=True) as render:
            for i in range(600):
                counts, _, hdr = render(first + 600 + i, 2 if i >= 540 else 0, q)
                signature.update(counts[:, :7].tobytes())
                if hdr is not None:
                    image += hdr[:, :, :3]
        assert signature.hexdigest() == previous["high"]["ray_hash"]
        fields[name] = image / 60
    return off, fields


def compare(region, mask, ref, fields):
    def blocks(rgb):
        return region.means(rgb @ WEIGHTS)[mask]
    targets = [blocks(rgb) for rgb in ref]
    goal = np.mean(targets, axis=0)
    result = dict(blocks=len(goal), cycles_mean=float(goal.mean()),
                  cycles_seed_mae=float(abs(targets[0] - targets[1]).mean()))
    errors = {}
    for name, rgb in fields.items():
        values = blocks(rgb)
        errors[name] = abs(values - goal)
        result[name] = dict(mean=float(values.mean()), ratio_of_means=float(values.mean() / goal.mean()),
                            signed_error=float((values - goal).mean()), mae=float(errors[name].mean()),
                            mae_by_cycles_seed=[float(abs(values - t).mean()) for t in targets])
    result["candidate_closer"] = int((errors["candidate"] < errors["standard"]).sum())
    result["standard_closer"] = int((errors["standard"] < errors["candidate"]).sum())
    return result


def main():
    root = gpu.BASE.parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bpy-python", type=Path, default=ROOT / ".tools/namaqualand-blender/Scripts/python.exe")
    parser.add_argument("--gltf", type=Path, default=DEFAULT_FIXTURE.parent / "khronos/Models/Sponza/glTF/Sponza.gltf")
    args = parser.parse_args()
    out = root / "cycles-gallery"
    out.mkdir(exist_ok=True)
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    inputs = json.loads((sun / "inputs.json").read_bytes())
    assert fixture_digest(DEFAULT_FIXTURE) == inputs["fixture"]
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    delta = lit["linear"] - dark["linear"]
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    with np.load(root / "ea-persistent-audit/Persistent-regions.npz") as old:
        np.testing.assert_array_equal(old["block_yx"], np.argwhere(mask))
        excessive = mask.copy()
        excessive[mask] = (old["start"] == 0) & (old["progress"][-60:].mean(0) > 1.1)
    with TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        (off, lit1, lit2), check = cycles(work, args.gltf.resolve(), args.bpy_python.resolve())
        ddgi_off, images = ddgi(work, root, dark, dark["valid"])
        gains = {k: v - ddgi_off for k, v in images.items()}
        report = dict(fixture=inputs["fixture"], gltf=digest(args.gltf), checks=check,
                      ddgi_off_max=float(abs(ddgi_off).max()), cycles_off_max=float(abs(off).max()),
                      samples_per_lit_seed=4096, ddgi_frames=[541, 600], rays=224)
        expected = json.loads((root / "ea-history-cause/comparison.json").read_bytes())
        for name, selected in (("all", mask), ("late_overbright", excessive)):
            report[name] = compare(region, selected, [lit1 - off, lit2 - off], gains)
            for engine, rgb in images.items():
                progress = (region.means(rgb @ WEIGHTS)[selected] - dark["linear"][selected]) / delta[selected]
                np.testing.assert_allclose(np.median(progress), expected[engine][name + "_tail_median"], rtol=1e-5)
        sheet = Image.new("RGB", (3 * SHAPE[1], SHAPE[0] + 24))
        draw = ImageDraw.Draw(sheet)
        for j, (label, rgb) in enumerate((("Cycles", (lit1 + lit2) / 2), *images.items())):
            sheet.paste(Image.fromarray(display(rgb)), (j * SHAPE[1], 24))
            draw.text((j * SHAPE[1] + 4, 4), label, fill="white")
        sheet.save(out / "gallery-indirect.png")
        write_json(out / "comparison.json", report)
        print(json.dumps(report, indent=2), flush=True)


if __name__ == "__main__":
    main()
