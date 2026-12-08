"""Compare probe 4468 and its wall receivers at the same normals in the gallery."""

import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from history_cause import initialize
from probe_substitution import DEFAULT_FIXTURE, EVIDENCE, GLTF, PYTHON, SUN, frozen, light_tiles, receiver_taps, selection
from run import fixture_digest
from spatial_compare import RUN, Region, WEIGHTS, capture, digest, gpu, phase, prepare_checkpoint, write_json
from wake_convergence import atlas


OUT = RUN / "probe-wall-4468"
PROBE = 4468


def prepare():
    prior = json.loads((EVIDENCE / "sponza-ddgi-spatial-weights.json").read_bytes())
    exe = RUN / "ea-persistent/capture.exe"
    assert digest(exe) == prior["executables"]["original"]
    assert fixture_digest(DEFAULT_FIXTURE) == prior["fixture"]
    assert digest(GLTF) == json.loads((EVIDENCE / "sponza-ddgi-cycles-indirect.json").read_bytes())["gltf"]
    reference = np.load(EVIDENCE / "sponza-ddgi-selection-windows.npz")
    coords = reference["block_yx"]
    y, x, group, blocks, _, refs = selection()
    assert tuple(blocks[1]) == (30, 16)
    y, x = y[group == 1], x[group == 1]
    dark = dict(np.load(SUN / "dark/reference.npz"))
    region = Region(np.load(SUN / "geometry.npz")["mask"])
    mask = np.zeros_like(region.keep)
    mask[tuple(coords.T)] = True
    first = int(dark["index"])+1
    with TemporaryDirectory(dir=OUT) as temp:
        work = Path(temp)
        warm, end, native = (work / p for p in ("warm", "end", "native"))
        warm.mkdir()
        end.mkdir()
        prepare_checkpoint(RUN / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "init", True)
        _, signature, _, _ = phase(exe, work / "init", warm, first, True, False, dark)
        assert signature == json.loads((exe.parent / "comparison.json").read_bytes())["gallery"]["ray_count_hashes"]["dark"]
        series, _ = capture(exe.parent, "low", warm, first+600, dark, region, mask, None, prior["low"]["ray_hash"], save=end)
        np.testing.assert_array_equal(series, np.load(RUN / "spatial-weights/low-original.npz")["linear"])
        initialize(end, native, False)
        index = first+1199
        data = receiver_taps(native, index, y, x)
        match = data["ids"] == PROBE
        assert np.all(match.sum(1) == 1)
        row, tap = np.nonzero(match)
        with gpu.renderer(73, native, taps=gpu.BASE / "receiver-geometry", validate=True) as render:
            def read(base):
                return np.stack([render(index, 10 | ((base+i) << 4))[2][y, x, :3] for i in range(8)], axis=1).astype("f8")
            taps = read(16)
            normals = read(24)[row, tap]
        normal_length = np.linalg.norm(normals, axis=1)
        np.testing.assert_allclose(normal_length, 1, atol=.001)
        normals /= normal_length[:, None]
        slots = data["slots"]
        published = atlas(native, "r+")
        live = frozen(native, index, y, x)
        # This checkpoint is private and disposable after the calibration draws.
        published[slots, :64, :3] = 0
        published.flush()
        black = frozen(native, index, y, x)
        published[slots, :64, :3] = .5**.2
        published.flush()
        scale = (frozen(native, index, y, x)-black)/(2*float(np.float16(.5**.2))**5)
        del published
        w = data["weight"].astype("f8")
        w /= w.sum(1)[:, None]
        mean = (w[:, :, None]*taps).sum(1)
        np.testing.assert_allclose(black+2*scale*mean**2, live, rtol=.008, atol=2e-6)
        np.savez(OUT / "inputs.npz", y=y, x=x, probe=data["positions"][slots == PROBE][0],
                 surface=data["surface"], biased=data["biased"], normals=normals, probe_tap=taps[row, tap],
                 weight=w[row, tap], mean=mean, scale=scale, black=black, live=live, refs=refs[:, 1])


def tiled(values, normals):
    # Replicate ddgi_oct and the filtered, gamma-encoded GPU tile.
    n = normals / abs(normals).sum(1)[:, None]
    xy = n[:, :2]
    uv = np.where(n[:, 2:] < 0, (1-abs(xy[:, ::-1])) * np.where(xy<0, -1, 1), xy)
    pixel = (uv*.5+.5)*6+.5
    cell = pixel.astype(int)
    u, v = (pixel-cell).T
    ids = (cell[:, 0]+8*cell[:, 1])[:, None]+[0, 1, 8, 9]
    w = np.stack(((1-u)*(1-v), u*(1-v), (1-u)*v, u*v), axis=1)
    tile = light_tiles(values[None])[0].astype("f2").astype("f8")
    return 2*(tile[ids]*w[:, :, None]).sum(1)**5


def plot(data, levels):
    # Each cell is one camera pixel, all panels use one un-tonemapped luminance scale.
    fields = [levels[name] @ WEIGHTS for name in ("native", "cycles_probe", "cycles_wall")]
    maximum = max(f.max() for f in fields)
    img = Image.new("RGB", (836, 270), "#182029")
    draw = ImageDraw.Draw(img)
    font = ImageFont.load_default(size=15)
    draw.text((12, 9), "Gallery, row 30 / column 16    |    Incident irradiance / pi", font=font)
    with Image.open(EVIDENCE / "sponza-ddgi-cycles-indirect.png") as sheet:
        scene = sheet.crop((0, 24, 576, 468)).resize((234, 180))
    img.paste(scene, (12, 60))
    x0, y0 = 12+int(16*12*234/576), 60+int(30*12*180/444)
    draw.rectangle((x0-2, y0-2, x0+7, y0+7), outline="#ffca59", width=2)
    draw.text((12, 36), "Cycles camera", font=font)
    for i, (label, values) in enumerate(zip(("DDGI at probe", "Cycles at probe", "Cycles at wall"), fields)):
        left = 262+190*i
        draw.text((left, 36), label, font=font)
        draw.rectangle((left, 60, left+179, 239), fill="#505766")
        for y, x, value in zip(data["y"]%12, data["x"]%12, values):
            intensity = round(255*value/maximum)
            xx, yy = left+15*int(x), 60+15*int(y)
            draw.rectangle((xx, yy, xx+14, yy+14), fill=(intensity,)*3)
    draw.text((12, 247), f"Matched wall normals per pixel    |    Black = 0, white = {maximum:.3f}, gray-blue = outside mask",
              font=font)
    img.save(OUT / "probe-wall.png")


def summarize():
    data = np.load(OUT / "inputs.npz")
    w = data["weight"]
    goal = data["refs"].mean()
    prior = json.loads((EVIDENCE / "sponza-ddgi-spatial-split.json").read_bytes())
    rows = prior["low"]["camera_probe_effects_frame_600"]["30,16"]["probes"]
    np.testing.assert_allclose(w.mean(), next(r["original_weight"] for r in rows if r["id"] == PROBE))
    cube = RUN / "probe-substitution"
    previous = np.load(cube / "inputs.npz")
    slot, = np.flatnonzero(previous["slots"] == PROBE)
    np.testing.assert_array_equal(previous["positions"][slot], data["probe"])
    result = dict(block_yx=[30, 16], seed=73, frame_after_sun_on=600, rays_per_probe=prior["low"]["rays_per_probe"],
                  pixels=len(w), probe=PROBE, position=data["probe"].tolist(), mean_weight=float(w.mean()),
                  cycles_camera_seeds=data["refs"].tolist(), camera_native_ratio=float((data["live"]@WEIGHTS).mean()/goal),
                  estimates=[])
    native = 2*data["probe_tap"]**2
    captures = [np.load(OUT / f"cycles-{s}.npz") for s in (1, 2)]
    camera = np.load(OUT / "camera-control.npz")
    for seed, sample in enumerate(captures, 1):
        probe, wall = sample["probe"], sample["wall"]
        levels = {"native": native, "cycles_tile": tiled(sample["tile"], data["normals"]),
                  "cycles_probe": probe, "cycles_wall": wall}
        mean_light, substituted, alone = {}, {}, {}
        for name, light in levels.items():
            mean_light[name] = float((light @ WEIGHTS).mean())
            mixed = data["mean"]+w[:, None]*(np.sqrt(light/2)-data["probe_tap"])
            substituted[name] = float(((data["black"]+2*data["scale"]*mixed**2) @ WEIGHTS).mean()/goal)
            alone[name] = float(((data["black"]+data["scale"]*light) @ WEIGHTS).mean()/goal)
        np.testing.assert_allclose(substituted["native"], result["camera_native_ratio"], rtol=.005)
        old = np.load(cube / f"tiles-{seed}.npy")[slot]
        cube_error = abs(old-sample["tile"]).mean()/old.mean()
        if cube_error > .1:
            raise ValueError(f"probe cubemap disagrees with the earlier integration: {cube_error:.3f}")
        dist = np.linalg.norm(data["surface"]-data["probe"], axis=1)
        result["distance_metres_min_median_max"] = np.percentile(dist, [0, 50, 100]).tolist()
        result["blocked_segments"] = int(sample["blocked"].sum())
        wall_y, probe_y = wall @ WEIGHTS, probe @ WEIGHTS
        ordinary = float((camera[f"ordinary_{seed}"] @ WEIGHTS).mean())
        np.testing.assert_allclose(ordinary, data["refs"][seed-1], rtol=1e-6)
        narrow = camera[f"narrow_{seed}"]
        diffuse, albedo = camera[f"indirect_narrow_{seed}"], camera[f"color_narrow_{seed}"]
        np.testing.assert_allclose(diffuse*albedo, narrow, atol=1e-7)
        camera_check = dict(ordinary=ordinary, narrow=float((narrow @ WEIGHTS).mean()),
                            narrow_diffuse_indirect=float((diffuse @ WEIGHTS).mean()),
                            wall_times_cycles_color=float(((wall*albedo) @ WEIGHTS).mean()),
                            wall_times_ddgi_material=float(((wall*data["scale"]) @ WEIGHTS).mean()))
        axis = abs(data["normals"]).argmax(1)
        by_orientation = {}
        for j in np.unique(axis):
            rows = axis == j
            by_orientation["xyz"[j]] = dict(pixels=int(rows.sum()),
                probe_to_wall=float(probe_y[rows].mean()/wall_y[rows].mean()),
                brighter_at_wall=int((wall_y[rows] > probe_y[rows]).sum()))
        transects = []
        with np.load(OUT / f"path-{seed}.npz") as path:
            for i, interior in zip(path["rows"], path["light"]):
                relative = np.r_[probe_y[i], interior @ WEIGHTS, wall_y[i]]/wall_y[i]
                transects.append(dict(pixel_yx=[int(data["y"][i]), int(data["x"][i])],
                    distance_metres=float(dist[i]), blocked=bool(sample["blocked"][i]),
                    fraction_probe_to_wall=np.r_[0, path["fractions"], 1].tolist(),
                    fraction_of_wall_irradiance=relative.tolist()))
        result["estimates"].append(dict(seed=seed, face_size=int(sample["size"]), samples=int(sample["samples"]),
            irradiance_over_pi=mean_light, wall_brighter_pixels=int((wall_y>probe_y).sum()),
            ratio_probe_to_wall=mean_light["cycles_probe"]/mean_light["cycles_wall"],
            previous_cube_relative_mae=float(cube_error), camera_ratio_replacing_only_4468=substituted,
            camera_ratio_using_single_input=alone, by_dominant_normal_axis=by_orientation,
            camera_control=camera_check, probe_to_wall_paths=transects))
    write_json(OUT / "comparison.json", result)
    plot(data, levels)
    print(json.dumps(result, indent=2), flush=True)


def main():
    OUT.mkdir(exist_ok=True)
    prepare()
    subprocess.run([PYTHON, Path(__file__).with_name("cycles_probe_wall.py"), GLTF, DEFAULT_FIXTURE, OUT], check=True)
    summarize()


if __name__ == "__main__":
    main()
