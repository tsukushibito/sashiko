"""Deterministic, consumer-owned Bistro IBL cook; no runtime GPU preprocessing.

Normal Python invokes the repository's pinned Blender only to decode Radiance.
All convolution and DFG integration uses explicit float64 NumPy arithmetic.
Images are top-origin, tightly packed little-endian RGBA16F, mip zero first.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np


SOURCE_SHA256 = "5eb82f21bced3f7e901774083cfee1a05fd2bcf22f56ff699f3171c1eec65a50"
BLENDER_VERSION = (4, 5, 16)
BLENDER_BUILD = "3f6797307da5"
MAPPING = "u=fract(.5+atan2(z,x)/(2*pi));v=acos(y)/pi;top-origin;U-repeat/V-clamp"
DIFFUSE_SIZE = (128, 64)
SPECULAR_SIZE = (1024, 512)
BRDF_SIZE = (256, 256)
SAMPLES = 1024


sys.path.insert(0, str(Path(__file__).resolve().parents[5] / "tools/sashiko-asset-cook/python"))
import ibl_filter
from ibl_filter import (MAX_PREFILTER_LOD, brdf_lut, capped_source, finite_rgb,
                        image_record, irradiance, prefilter, radiance_bytes, require)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def tool_hash():
    inputs = (Path(__file__), Path(ibl_filter.__file__))
    return hashlib.sha256(b"\0".join(p.read_text(encoding="utf-8").encode("utf-8") for p in inputs)).hexdigest()


def decode_blender(source, blender):
    source = Path(source).resolve(strict=True)
    require(digest(source) == SOURCE_SHA256, "Pinned Bistro environment SHA-256 mismatch")
    with tempfile.TemporaryDirectory(prefix="renderer-ibl-decode-") as temporary:
        decoded = Path(temporary) / "decoded.npy"
        command = [str(Path(blender).resolve(strict=True)), "--background", "--factory-startup", "--threads", "1",
                   "--python-exit-code", "1", "--python", str(Path(__file__).resolve()), "--",
                   "--decode-blender", str(source), str(decoded)]
        completed = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
        require(completed.returncode == 0, f"Pinned Blender decode failed: {completed.stdout}\n{completed.stderr}")
        metadata = json.loads(decoded.with_suffix(".json").read_text(encoding="utf-8"))
        pixels = np.load(decoded, allow_pickle=False)
    require(tuple(metadata["version"]) == BLENDER_VERSION and metadata["build"] == BLENDER_BUILD,
            "Pinned Blender build is required")
    require(metadata["numpy"] == "1.26.4", "Pinned Blender NumPy 1.26.4 is required")
    require(pixels.shape == (2048, 4096, 4), "Pinned environment dimensions disagree")
    return finite_rgb(pixels), metadata


def cook(source, output, blender, *, samples=SAMPLES, chunk=64):
    require(samples in (1024, 4096, 16384), "Samples must follow the fixed pilot ladder")
    output = Path(output)
    output.mkdir(parents=True, exist_ok=True)
    pixels, decoder = decode_blender(source, blender)
    source_hash = digest(source)
    pixels = capped_source(pixels)
    print("IBL cook: diffuse", flush=True)
    diffuse = irradiance(pixels, *DIFFUSE_SIZE, samples=samples, chunk=chunk)
    print("IBL cook: specular", flush=True)
    specular = prefilter(pixels, *SPECULAR_SIZE, samples=samples, chunk=chunk)
    print("IBL cook: BRDF", flush=True)
    brdf = brdf_lut(*BRDF_SIZE, samples=samples)
    images = {"diffuse": image_record(output, "diffuse", [diffuse]),
              "specular": image_record(output, "specular", specular),
              "brdf": image_record(output, "brdf", [brdf])}
    # Godot Sky's longitude convention differs by a quarter turn. Keep the
    # canonical Renderer maps unchanged, and publish this explicit derivative.
    rotated = np.roll(pixels, -pixels.shape[1] // 4, axis=1)
    panorama = output / "godot-panorama.hdr"
    panorama.write_bytes(radiance_bytes(rotated))
    record = dict(schema_version=1, max_prefilter_lod=MAX_PREFILTER_LOD,
                  source=dict(sha256=source_hash, byte_length=Path(source).stat().st_size,
                                               width=4096, height=2048),
                  lighting=dict(strength=3, yaw_degrees=0), images=images,
                  recipe=dict(version=1, mapping=MAPPING, cap=4, strength_applied=False, yaw_applied=False,
                              diffuse_storage="irradiance E; shader divides by pi", brdf_storage="A,B,0,1; f0*A+B",
                              distribution="isotropic GGX; alpha=max(roughness^2,1e-3)",
                              visibility="height-correlated Smith", samples=samples, sequence="Hammersley base2",
                              diffuse_size=list(DIFFUSE_SIZE), specular_size=list(SPECULAR_SIZE),
                              brdf_size=list(BRDF_SIZE), max_prefilter_lod=MAX_PREFILTER_LOD,
                              specular_roughness="min(mip,max_prefilter_lod)/max_prefilter_lod",
                              source_cap_arithmetic="float32 before resampling", integration_arithmetic="float64",
                              numpy=np.__version__, decoder=decoder, tool_sha256_utf8_lf=tool_hash()),
                  godot_panorama=dict(path=panorama.name, sha256=digest(panorama), byte_length=panorama.stat().st_size,
                                      width=4096, height=2048, format="radiance-rgbe", rotation_columns=1024,
                                      mapping="new[x]=source[(x+W/4)%W]", strength_applied=False, yaw_applied=False,
                                      quantization="RGBE shared-exponent, floor channels; separate from raw RGBA16F IBL"))
    (output / "manifest.json").write_text(json.dumps(record, indent=2, sort_keys=True, allow_nan=False) + "\n",
                                         encoding="utf-8")
    return record


def main():
    if "--decode-blender" in sys.argv:
        import bpy
        index = sys.argv.index("--decode-blender")
        source, output = map(Path, sys.argv[index + 1:index + 3])
        require(bpy.app.version == BLENDER_VERSION and bpy.app.build_hash.decode() == BLENDER_BUILD,
                "Pinned Blender 4.5.16 build required")
        image = bpy.data.images.load(str(source.resolve(strict=True)), check_existing=False)
        pixels = np.empty(len(image.pixels), dtype=np.float32)
        image.pixels.foreach_get(pixels)
        pixels = pixels.reshape(image.size[1], image.size[0], 4)[::-1].copy()
        np.save(output, pixels, allow_pickle=False)
        output.with_suffix(".json").write_text(json.dumps(dict(version=list(bpy.app.version),
                                                              build=bpy.app.build_hash.decode(), numpy=np.__version__)),
                                                encoding="utf-8")
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--blender", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=SAMPLES)
    parser.add_argument("--chunk", type=int, default=64)
    args = parser.parse_args()
    result = cook(args.source, args.output, args.blender, samples=args.samples, chunk=args.chunk)
    print(json.dumps(dict(manifest=str(args.output / "manifest.json"), images=result["images"]), sort_keys=True))


if __name__ == "__main__":
    main()
