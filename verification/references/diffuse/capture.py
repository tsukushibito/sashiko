"""Cook public glTFs with each diffuse policy and capture matched linear GPU frames."""

import argparse
import hashlib
import io
import struct
import json
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image, ImageDraw

MODELS = ("lambert", "burley2012", "chan2018", "eon")
FIXTURES = {"MetalRoughSpheres": (11.5, -0.15), "CompareNormal": (2.2, 0)}


def srgb(rgb):
    rgb = np.maximum(rgb, 0)
    return np.uint8(
        np.round(
            np.clip(
                np.where(
                    rgb < 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055
                ),
                0,
                1,
            )
            * 255
        )
    )


def cook_source(source, root):
    """The cooker accepts PNG payloads. Preserve decoded JPEG texels in a derived GLB."""
    data = source.read_bytes()
    (size,) = struct.unpack_from("<I", data, 12)
    doc = json.loads(data[20 : 20 + size])
    binary = bytearray(data[28 + size :])
    changed = False
    for image in doc.get("images", []):
        if image.get("mimeType") != "image/jpeg":
            continue
        view = doc["bufferViews"][image["bufferView"]]
        start = view.get("byteOffset", 0)
        decoded = Image.open(io.BytesIO(binary[start : start + view["byteLength"]]))
        png = io.BytesIO()
        decoded.save(png, format="PNG")
        binary.extend(bytes(-len(binary) % 4))
        image["bufferView"] = len(doc["bufferViews"])
        doc["bufferViews"].append(
            dict(buffer=0, byteOffset=len(binary), byteLength=png.tell())
        )
        binary.extend(png.getvalue())
        image["mimeType"] = "image/png"
        changed = True
    if not changed:
        return source
    doc["buffers"][0]["byteLength"] = len(binary)
    binary.extend(bytes(-len(binary) % 4))
    encoded = json.dumps(doc).encode()
    encoded += b" " * (-len(encoded) % 4)
    result = root / (source.stem + "-png.glb")
    result.write_bytes(
        struct.pack(
            "<4sIIII",
            b"glTF",
            2,
            28 + len(encoded) + len(binary),
            len(encoded),
            0x4E4F534A,
        )
        + encoded
        + struct.pack("<I4s", len(binary), b"BIN\0")
        + binary
    )
    return result


def settings(distance, height, model):
    return dict(
        views={
            "front": dict(
                position=[0, height, distance],
                forward=[0, 0, -1],
                up=[0, 1, 0],
                vertical_fov_degrees=50,
                mirror_x=False,
            )
        },
        sun_direction=[-0.43, 0.48, 0.76],
        sun_color=[1, 1, 1],
        sun_lux=3,
        sky_color=[0, 0, 0],
        shadow_resolution=256,
        shadow_distance=40,
        backdrop=dict(width=1, height=1, mip_levels=1, data="black.rgba16f"),
        diffuse_policy={"default": model},
    )


def capture(viewer, package, view, api, technique, extent, dest, frames):
    proc = subprocess.run(
        [viewer, "--api", api, package, view, "--meter", *map(str, extent), dest, technique, str(frames)],
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    samples = json.loads(proc.stdout.strip().splitlines()[-1])["graph_gpu_us"]
    width, height = extent
    image = np.fromfile(dest, "<f2").reshape(height, width, 4)[:, :, :3].astype("f4")
    if not np.isfinite(image).all() or np.ptp(image) <= 0:
        raise ValueError(f"Invalid capture {dest}")
    return image, samples


def run(args):
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=True)
    (root / "black.rgba16f").write_bytes(bytes(8))
    extent = (640, 384)
    metrics = {}
    for fixture, (distance, height) in FIXTURES.items():
        source = args.assets / (fixture + ".glb")
        prepared = cook_source(source, root)
        rows = []
        for model in MODELS:
            recipe = root / f"{fixture}-{model}.json"
            recipe.write_text(json.dumps(settings(distance, height, model)))
            package = recipe.with_suffix("")
            subprocess.run(
                [args.cooker, "scene", prepared, recipe, package], check=True
            )
            baseline = None
            for api in args.apis:
                for technique in ("forward-plus", "visibility-buffer"):
                    key = f"{fixture}-{model}-{api}-{technique}"
                    image, samples = capture(
                        args.viewer,
                        package,
                        "front",
                        api,
                        technique,
                        extent,
                        root / (key + ".bin"),
                        args.frames,
                    )
                    if baseline is None:
                        baseline = image
                        rows.append(Image.fromarray(srgb(image)))
                    delta = np.abs(image - baseline)
                    metrics[key] = dict(
                        graph_gpu_us=samples,
                        mean_abs_rgb=float(delta.mean()),
                        max_abs_rgb=float(delta.max()),
                        scene_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
                    )
                    (root / "captures.json").write_text(json.dumps(metrics, indent=2))
        sheet = Image.new("RGB", (extent[0] * 2, (extent[1] + 25) * 2))
        draw = ImageDraw.Draw(sheet)
        for index, (label, tile) in enumerate(zip(MODELS, rows)):
            x, y = index % 2 * extent[0], index // 2 * (extent[1] + 25)
            draw.text((x + 8, y + 5), label, fill="white")
            sheet.paste(tile, (x, y + 25))
        sheet.save(root / (fixture + ".png"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cooker", required=True, type=Path)
    parser.add_argument("--viewer", required=True, type=Path)
    parser.add_argument("--apis", nargs="+", default=["vulkan", "d3d12"])
    parser.add_argument("--frames", type=int, default=12)
    run(parser.parse_args())
