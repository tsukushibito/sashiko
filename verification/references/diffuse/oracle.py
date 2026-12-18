"""Known planar receiver: compare cooked per-material overrides to an FP64 radiance oracle."""

import argparse
import json
from pathlib import Path
import subprocess

import numpy as np

from capture import capture, settings
from reference import MODELS, diffuse, geometry, specular, vector


def plane(dest, color, metallic):
    attrs = (
        np.array([[-1, -1, 0], [1, -1, 0], [0, 1, 0]], "<f4"),
        np.array([[0, 0, 1]] * 3, "<f4"),
        np.array([[0, 0], [1, 0], [0.5, 1]], "<f4"),
    )
    data = b"".join(a.tobytes() for a in attrs)
    views, accessors, offset = [], [], 0
    for i, a in enumerate(attrs):
        views.append(dict(buffer=0, byteOffset=offset, byteLength=a.nbytes))
        accessors.append(
            dict(
                bufferView=i,
                componentType=5126,
                count=3,
                type="VEC" + str(a.shape[1]),
                min=a.min(0).tolist(),
                max=a.max(0).tolist(),
            )
        )
        offset += a.nbytes
    dest.with_suffix(".bin").write_bytes(data)
    dest.write_text(
        json.dumps(
            dict(
                asset=dict(version="2.0"),
                scene=0,
                scenes=[dict(nodes=[0])],
                nodes=[dict(mesh=0)],
                meshes=[
                    dict(
                        primitives=[
                            dict(
                                attributes=dict(POSITION=0, NORMAL=1, TEXCOORD_0=2),
                                material=0,
                            )
                        ]
                    )
                ],
                materials=[
                    dict(
                        pbrMetallicRoughness=dict(
                            baseColorFactor=[*color, 1],
                            metallicFactor=metallic,
                            roughnessFactor=0.45,
                        )
                    )
                ],
                accessors=accessors,
                bufferViews=views,
                buffers=[dict(byteLength=len(data), uri=dest.with_suffix(".bin").name)],
            )
        )
    )


def energy():
    z, w = np.polynomial.legendre.leggauss(72)
    cos_theta = (z + 1) / 2
    cosines, phi = np.meshgrid(cos_theta, np.arange(144) * np.pi / 72, indexing="ij")
    light = vector(np.arccos(cosines.ravel()), phi.ravel())
    wt = np.broadcast_to(w[:, None] * np.pi / 144, cosines.shape).ravel() * light[:, 2]
    results = {}
    for m in MODELS:
        response = []
        for rough in (0.0, 0.5, 1.0):
            for theta in (0, 45, 75, 85):
                v = vector(np.radians(theta), 0.0)
                g = geometry(light, v)
                value = diffuse(m, g, 1.0, 0.04, rough)
                response.append(float(wt @ value[:, 0]))
        results[m] = dict(
            white_diffuse_min=min(response), white_diffuse_max=max(response)
        )
    return results


def run(args):
    root = args.output.resolve()
    root.mkdir(exist_ok=True, parents=True)
    (root / "black.rgba16f").write_bytes(bytes(8))
    source = root / "receiver.gltf"
    albedo = np.array([0.18, 0.32, 0.07])
    report = {"hemisphere": energy(), "measurements": []}
    # Odd dimensions give a center pixel exactly at the world origin.
    for ti, tv, azimuth, metallic in [
        (0, 0, 0, 0),
        (55, 35, 180, 0),
        (78, 67, 0, 0),
        (35, 35, 180, 1),
    ]:
        plane(source, albedo, metallic)
        f0 = albedo if metallic else 0.04
        light = vector(np.radians(ti), 0.0)
        view = vector(np.radians(tv), np.radians(azimuth))
        g = geometry(light, view)
        for m in MODELS:
            # Cook an independent roughness (0.82) while keeping GGX at 0.45.
            recipe = settings(3, 0, "lambert")
            recipe["diffuse_policy"]["materials"] = {
                "receiver.gltf#material:0": {"model": m, "roughness": 0.82}
            }
            # Receiver is three metres away; keep it outside the verification shadow volume.
            recipe["shadow_distance"] = 0.3
            recipe["sun_direction"] = light.tolist()
            recipe["views"]["front"].update(
                position=(view * 3).tolist(), forward=(-view).tolist()
            )
            path = root / "recipe.json"
            path.write_text(json.dumps(recipe))
            package = root / "receiver"
            subprocess.run([args.cooker, "scene", source, path, package], check=True)
            expected = (
                3
                * light[2]
                * (
                    diffuse(m, g, albedo * (1 - metallic), f0, 0.82, 0.45)
                    + specular(g, f0, 0.45)
                )
            )
            for api in args.apis:
                for tech in ("forward-plus", "visibility-buffer"):
                    image, _ = capture(
                        args.viewer,
                        package,
                        "front",
                        api,
                        tech,
                        (65, 65),
                        root / "frame.bin",
                        0,
                    )
                    actual = image[32, 32]
                    report["measurements"].append(
                        dict(
                            model=m,
                            metallic=metallic,
                            api=api,
                            technique=tech,
                            angles=[ti, tv, azimuth],
                            expected=expected.tolist(),
                            actual=actual.tolist(),
                            max_error=float(max(abs(expected - actual))),
                        )
                    )
    (root / "oracle.json").write_text(json.dumps(report, indent=2))
    for row in report["measurements"]:
        if not np.allclose(row["actual"], row["expected"], rtol=0.012, atol=0.0005):
            raise ValueError(row)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cooker", required=True, type=Path)
    parser.add_argument("--viewer", required=True, type=Path)
    parser.add_argument("--apis", nargs="+", default=["vulkan", "d3d12"])
    run(parser.parse_args())
