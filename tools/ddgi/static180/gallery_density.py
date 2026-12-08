"""Measure gallery probe spacing with the persistent-wake capture and stock Forward pass."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
import zipfile

import numpy as np
from PIL import Image, ImageDraw

from cycles_compare import cv2, read_image
from probe_relocation import EVIDENCE, EXE, RUN, SHAPE, SUN, TARGET, WEIGHTS, atlas, gpu, initialize
from probe_substitution import AUDIT
from run import DEFAULT_FIXTURE, ROOT, digest, display, fixture_digest, write_json


OUT = RUN / "gallery-density"
START = np.array([-8.5, -.5, -5.5])
SPAN = np.array([20, 5, 9])
REGIONS = ("ceiling", "floor", "pillar", "fabric", "target_pillar", "target_fabric", "all")


def build(*, output=OUT, scene_bounds=None):
    original = EXE.parent / "src/capture"
    driver = output / "driver"
    driver.mkdir(exist_ok=True)
    main = (original / "src/main.rs").read_text(encoding="utf8")
    before = main.index("    let grid = DdgiVolume::new(")
    after = main.index("    .with_max_ray_distance", before)
    if scene_bounds is None:
        center = "[1.5, 2., -1.]"
        grid = """    let scale: u32 = std::env::var("SASHIKO_GALLERY_SCALE")?.parse()?;
    let counts = [20, 5, 9].map(|length| length * scale + 1);
    let probes = counts.iter().product::<u32>() as usize;
    let spacing = 1.0 / scale as f32;
    let bias = spacing * (counts[1] - 1) as f32 / (10.0 * counts[1] as f32 - 2.0);
    let first = [-8.5, -0.5, -5.5];
    let last = [11.5, 4.5, 3.5];
"""
    else:
        first, last = scene_bounds
        center = str(((first+last)/2).tolist())
        dims = np.rint(2*(last-first)).astype(int)+1
        grid = f"""    let counts: [u32; 3] = {dims.tolist()};
    let probes = counts.iter().product::<u32>() as usize;
    let smallest = *counts.iter().min().unwrap() as f32;
    let bias = 0.5 * (smallest - 1.0) / (10.0 * smallest - 2.0);
    let first = {first.tolist()};
    let last = {last.tolist()};
"""
    main = main[:before] + grid + "    let grid = DdgiVolume::new(first.map(|x| x-bias), last.map(|x| x+bias), counts)?\n" + main[after:]
    main = main.replace("const PROBES: usize = 34 * 16 * 22;", "").replace("PROBES", "probes")
    assert main.count("[0., 5., 0.]") == 2
    main = main.replace("[0., 5., 0.]", center)
    # Dense ray buffers need not share a single initial upload. Keep the normal
    # Graph capacity and completion checks, and reuse a bounded staging range.
    main = main.replace("sizes.iter().sum::<u64>() + hdr.byte_len().unwrap()", "64u64 << 20")
    main = main.replace("upload_bytes: sizes.iter().sum::<u64>() as usize", "upload_bytes: 32 << 20")
    begin = main.index("    let imports = keys")
    finish = main.index("    drop(init);", begin)
    main = main[:begin] + """    const CHUNK: usize = 32 << 20;
    for (&key, data) in keys.iter().zip(&init) {
        let buffer = renderer.runtime().refresh_buffer(key)?;
        let mut initial = renderer.begin_frame()?;
        let g = initial.graph();
        let id = g.import_buffer("initial", &buffer)?;
        let first = &data[..data.len().min(CHUNK)];
        g.upload_buffer("initialize", id, 0, first)?;
        for (part, chunk) in data.chunks(CHUNK).enumerate().skip(1) {
            if chunk != &first[..chunk.len()] { return Err("nonuniform setup page".into()); }
            g.copy_buffer("repeat initial page", id, 0, id, (part * CHUNK) as u64, chunk.len() as u64)?;
        }
        g.export_buffer(id)?;
        let ticket = initial.submit()?;
        renderer.runtime().wait_for_frame(ticket.id(), Duration::from_secs(60))?.ok_or("setup timeout")?;
    }
""" + main[finish:]
    main = main.replace("for i in saved {\n                saves.push", "for i in [1] {\n                saves.push")
    main = main.replace('g.readback_buffer("checkpoint", ids[i], 0, sizes[i])', 'g.readback_buffer("checkpoint", ids[i], 0, 64)')
    main = main.replace("let mut data = vec![0; sizes[i] as usize];", "let mut data = vec![0; 64];")
    if scene_bounds is not None:
        main = main.replace('let pose = "gallery";', 'let pose = std::env::var("SASHIKO_CAPTURE_VIEW")?;')
        main = main.replace('out.join("scene"), pose,', 'out.join("scene"), &pose,')
        # Frozen shaded draws reuse the current field without touching a debug tap selector.
        start = main.index("        if flags & 8 != 0 {")
        end = main.index("            let camera = DdgiCamera", start)
        main = main[:start] + "        if flags & 8 == 0 {\n" + main[end:]
    (driver / "src").mkdir(exist_ok=True)
    (driver / "src/main.rs").write_text(main, encoding="utf8")
    manifest = (original / "Cargo.toml").read_text().replace('path="asset"', f'path="{(original / "asset").as_posix()}"')
    (driver / "Cargo.toml").write_text(manifest, encoding="utf8")
    shutil.copyfile(original / "Cargo.lock", driver / "Cargo.lock")
    subprocess.run(["cargo", "build", "--offline", "--release", "--features", "counters",
                    "--manifest-path", driver / "Cargo.toml", "--target-dir", ROOT / "target"], check=True)
    shutil.copyfile(ROOT / "target/release/ddgi-capture.exe", output / "density.exe")


def masks():
    with np.load(EVIDENCE / "sponza-ddgi-gallery-density-regions.npz") as selection:
        bits = selection["bits"]
    assert bits.shape == SHAPE
    return {name: (bits & (1 << i)) != 0 for i, name in enumerate(REGIONS)}


def capture(scale, budget, frames, seed=73, target=TARGET):
    baseline = json.loads((EVIDENCE / "sponza-ddgi-wall-relocation.json").read_bytes())
    assert fixture_digest(DEFAULT_FIXTURE) == baseline["fixture_sha256"]
    assert digest(EXE) == baseline["executable_sha256"]
    os.environ["SASHIKO_GALLERY_SCALE"] = str(scale)
    dims = SPAN * scale + 1
    gpu.PROBES = int(dims.prod())
    full = np.full(gpu.PROBES, 224, "u1")
    if budget and 32 * gpu.PROBES >= target:
        raise ValueError("classification alone exceeds the per-frame budget")
    groups = masks()
    reference = np.load(RUN / "wall-relocation/references.npz")["luminance"].astype("f8").mean(0)
    region_targets = [reference[mask].mean() for mask in groups.values()]
    label = f"{scale}x-{'budget' if budget else 'high'}"
    if budget and target != TARGET:
        label += f"-{target}"
    if seed != 73:
        label += f"-s{seed}"
    result = dict(scale=scale, spacing_m=1/scale, dims=dims.tolist(), budget=budget, frames=frames, seed=seed,
                  target_rays=target if budget else None, executable=digest(OUT / "density.exe"))
    start = 120
    with TemporaryDirectory(dir=OUT) as tmp:
        save = Path(tmp)
        with gpu.renderer(seed, save=save, executable=OUT / "density.exe", validate=True) as render:
            for i in range(start):
                counts, _, _ = render(i, 1 | (4 if i == start-1 else 0), full)
            header = np.fromfile(save / "state-1", "<f4", count=16).reshape(4, 4)
            np.testing.assert_allclose(header[1, :3], START, atol=2e-5)
            np.testing.assert_allclose(header[2, :3], 1/scale, atol=2e-6)
            np.testing.assert_array_equal(header[3, :3].view("<u4"), dims)
            result["receiver_bias_m"] = float(header[1, 3])
            active = counts[:, 2] > 0
            result["active"] = int(active.sum())
            total = np.zeros(7, "f8")
            image_sum = np.zeros(SHAPE, "f8")
            values = []
            windows = []
            code_min = np.full(SHAPE, np.inf)
            code_max = np.zeros(SHAPE)
            debt, overhead, cost = 0., 32*gpu.PROBES, 1.4
            for i in range(frames):
                quota = gpu.quotas(active, active, (target+debt-overhead)/cost, False, i) if budget else full
                counts, _, hdr = render(start+i, 2, quota)
                sums = counts[:, :7].sum(0).astype("f8")
                np.testing.assert_array_equal(counts[:,2], quota*active)
                total += sums
                debt += target-sums.sum()
                overhead = sums[[0,1,3,4,6]].sum()
                cost = 1 + sums[5]/max(1, sums[2])
                rgb = hdr[:, :, :3].astype("f4")
                lum = rgb @ WEIGHTS
                if i >= frames-60:
                    code = display(rgb) @ WEIGHTS
                    np.minimum(code_min, code, out=code_min)
                    np.maximum(code_max, code, out=code_max)
                image_sum += lum
                values.append([float(lum[s].mean()) for s in groups.values()])
                if (i+1)%60 == 0:
                    windows.append((image_sum/60).astype("f4"))
                    image_sum.fill(0)
                    ratios = np.mean(values[-60:], axis=0) / region_targets
                    print(label, "frame", i+1, "last-second ratios", ratios.round(3), flush=True)
    result["rays_per_frame"] = (total/frames).tolist()
    amplitude = code_max-code_min
    result["last_second_pixel_code_amplitude_p95"] = {
        name: float(np.percentile(amplitude[mask], 95)) for name, mask in groups.items()}
    result["mean_total"] = float(total.sum()/frames)
    if budget and abs(result["mean_total"]-target) > .001*target:
        raise ValueError(f"unmatched ray budget: {result['mean_total']} versus {target}")
    write_json(OUT / (label+".json"), result)
    np.savez_compressed(OUT / (label+".npz"), windows=windows, means=values)


def shaded_reference():
    with TemporaryDirectory(dir=OUT) as temp:
        state = Path(temp) / "lit"
        initialize(SUN / "lit", state, False)
        passes = []
        gpu.PROBES = 34*16*22
        for zero in (False, True):
            if zero:
                field = atlas(state, "r+")
                field[:, :64, :3] = 0
                field.flush()
                del field
            with gpu.renderer(73, state, executable=AUDIT, validate=True) as draw:
                passes.append([draw(1200, flags)[2][:,:,:3].astype("f4") @ WEIGHTS for flags in (10, 2058)])
    (shaded, indirect), (direct, black) = passes
    assert black.max() == 0 and np.abs(shaded-indirect-direct).mean() < 1e-5
    with zipfile.ZipFile(EVIDENCE / "sponza-settled-evidence.zip") as archive:
        combined = [read_image(cv2.imdecode(np.frombuffer(archive.read(f"cycles-gallery-{i}.exr"), "u1"), -1))
                    for i in (1,2)]
    return direct, np.mean(combined, axis=0, dtype="f8") @ WEIGHTS


def summarize():
    regions = masks()
    refs = np.load(RUN / "wall-relocation/references.npz")["luminance"].astype("f8")
    reference = refs.mean(0)
    direct, shaded_ref = shaded_reference()
    report = dict(regions={k: int(s.sum()) for k, s in regions.items()},
                  bounds=[START.tolist(), (START+SPAN).tolist()], target_budget=TARGET,
                  fixture_sha256=fixture_digest(DEFAULT_FIXTURE), control_executable=digest(EXE),
                  driver=digest(OUT / "density.exe"), region_mask_sha256=digest(EVIDENCE / "sponza-ddgi-gallery-density-regions.npz"),
                  runs={})
    with np.load(RUN / "wall-relocation/original-original.npz") as archived:
        image = archived["image"]
        report["previous_full_grid_9_to_10s"] = {
            k: dict(ratio=float(image[s].mean()/reference[s].mean()),
                    mae=float(abs(image[s]-reference[s]).mean())) for k,s in regions.items()}
    panels = {"Cycles": reference}
    for path in sorted(OUT.glob("*x-*.json")):
        label = path.stem
        run = json.loads(path.read_bytes())
        with np.load(path.with_suffix(".npz")) as data:
            windows = data["windows"].astype("f8")
            means = data["means"]
        count = len(windows)
        assert count >= 10 and len(means) == count*60
        # Average in time before taking spatial absolute errors.
        settled = windows[-5:].mean(0)
        first = windows[5:10].mean(0)
        if label in ("1x-high", "2x-high", "4x-high"):
            panels[f"{100/run['scale']:g} cm | 224 rays per active probe"] = settled
        run["regions"] = {}
        for j, (region, mask) in enumerate(regions.items()):
            goal = reference[mask]
            final = settled[mask]
            region_means = means[:, j].reshape(-1, 60).mean(1)
            ratio = region_means/goal.mean()
            run["regions"][region] = dict(
                ratio=float(final.mean()/goal.mean()), ratio_by_second=ratio.tolist(),
                mae=float(abs(final-goal).mean()), mae_by_cycles_seed=abs(final-refs[:,mask]).mean(1).tolist(),
                five_to_ten_ratio=float(first[mask].mean()/goal.mean()),
                five_to_ten_mae=float(abs(first[mask]-goal).mean()),
                shaded_ratio=float((final+direct[mask]).mean()/shaded_ref[mask].mean()),
                tail_temporal_sd=float(means[-60:,j].std()/goal.mean()),
                own_90pct_s=next((i/60 for i in range(6,len(means)+1)
                                   if (means[i-6:i,j] >= .9*final.mean()).all()), None))
        report["runs"][label] = run
    assert len(panels) == 4
    w, h = SHAPE[::-1]
    sheet = Image.new("RGB", (2*w, 2*(h+24)+25), "#1c252e")
    draw = ImageDraw.Draw(sheet)
    draw.text((8,5),"Gallery | diffuse indirect luminance | shared log scale | five-second mean",fill="white")
    for i, (name, panel) in enumerate(panels.items()):
        x, y = w*(i%2), 25+(h+24)*(i//2)
        gray = np.log1p(100000*np.maximum(panel,0))/np.log1p(100000*.02)
        pixels = np.repeat((255*np.clip(gray,0,1)).astype("u1")[:,:,None],3,axis=2)
        pixels[~regions["all"]] = [47,54,63]
        sheet.paste(Image.fromarray(pixels),(x,y+24))
        draw.text((x+8,y+4),name,fill="white")
    sheet.save(OUT / "indirect.png")
    write_json(OUT / "summary.json", report)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--build", action="store_true")
    ap.add_argument("--scale", type=int, choices=(1,2,4))
    ap.add_argument("--frames", type=int, default=600)
    ap.add_argument("--budget", action="store_true")
    ap.add_argument("--seed", type=int, default=73)
    ap.add_argument("--ray-budget", type=int, default=TARGET)
    ap.add_argument("--series", action="store_true", help="Run both finer grids and the affordable 50 cm budget control")
    ap.add_argument("--summary", action="store_true")
    args = ap.parse_args()
    OUT.mkdir(exist_ok=True)
    if args.build:
        build()
    if args.scale:
        assert args.frames >= 60 and args.frames%60 == 0
        capture(args.scale, args.budget, args.frames, args.seed, args.ray_budget)
    if args.series:
        for scale, budget in ((2, False), (4, False), (2, True)):
            capture(scale, budget, args.frames, args.seed)
    if args.summary:
        summarize()
