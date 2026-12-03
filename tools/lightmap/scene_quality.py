"""Measure linear E/pi of a cooked budget atlas against fixed, held-out paths."""

import argparse
import hashlib
import json
import os
import struct
import sys
from pathlib import Path

import numpy as np


def summarize(folder):
    atlas = json.loads((folder / "atlas.json").read_bytes())
    records = json.loads((folder / "comparison.json").read_bytes())
    if not records:
        raise ValueError("no reference receivers")
    keys = {(row[0], row[1]) for row in records}
    if len(keys) != len(records):
        raise ValueError("repeated source receiver")
    estimate, reference = (np.array([row[k] for row in records]) for k in (2, 3))
    delta = estimate - reference
    mae = float(np.abs(delta).mean())
    mean = float(reference.mean())
    pages = atlas["pages"]
    return dict(
        samples=atlas["samples"],
        reference_samples=4096,
        reference_receivers=len(keys),
        pages=len(pages),
        source_triangles=atlas["transport_triangles"],
        zero_area=atlas["zero_area"],
        drawing_faces=sum(p["faces"] for p in pages),
        mip_bytes=sum(p["bytes"] for p in pages),
        reference_mean=mean,
        mae=mae,
        relative_mae=mae / mean if mean else None,
        p95_max_rgb=float(np.percentile(abs(delta).max(axis=1), 95)),
        mean_bias=float(delta.mean()),
        trace_seconds=sum(p["trace_seconds"] for p in pages),
    )


def compare_lucy(folder, package, fixture_input, reference):
    from budget_compare import evaluate

    atlas = json.loads((folder / "atlas.json").read_bytes())
    (page,) = atlas["pages"]
    manifest = (package / "scene.json").read_bytes()
    if hashlib.sha256(manifest).hexdigest() != atlas["source"]:
        manifest = (
            package / "lighting-inputs" / (hashlib.sha256(manifest).hexdigest() + ".json")
        ).read_bytes()
    if hashlib.sha256(manifest).hexdigest() != atlas["source"]:
        raise ValueError("cooked package and atlas have different sources")
    source = json.loads(manifest)
    scene = json.loads(fixture_input.read_bytes())["lucy-room"]
    # Check every source triangle and its winding before transferring Cycles UVs.
    for placement, fixture_mesh in zip(source["placements"], scene["meshes"], strict=True):
        np.testing.assert_array_equal(placement["transform"], np.eye(4))
        mesh = source["primitives"][placement["primitive"]]["mesh"]
        blob = (package / "objects" / mesh["hash"]).read_bytes()
        magic, nv, ni = struct.unpack_from("<8sII", blob)
        if magic != b"RMESH001":
            raise ValueError("unsupported drawing mesh")
        pos = np.frombuffer(blob, "<f4", 12 * nv, 16).reshape(-1, 12)[:, :3]
        indices = np.frombuffer(blob, "<u4", ni, 16 + 48 * nv).reshape(-1, 3)
        np.testing.assert_allclose(pos[indices], fixture_mesh["triangles"], rtol=0, atol=3e-7)
    dtype = np.dtype([("mesh", "<u4"), ("source", "<u4"), ("corners", "<f4", (3, 5))])
    vertices, faces = [], []
    for i, (mesh, triangle, data) in enumerate(np.fromfile(folder / "0.faces", dtype)):
        bary = data[:, :3]
        positions = bary @ np.array(scene["meshes"][mesh]["triangles"][triangle])
        vertices.extend(zip(positions.tolist(), data[:, 3:].tolist()))
        faces.append([int(mesh), int(triangle), [3 * i, 3 * i + 1, 3 * i + 2], bary.tolist()])
    if len(faces) != page["faces"]:
        raise ValueError("incomplete drawing")
    meta = dict(
        page=page["size"], resident_bytes=page["bytes"], drawing_bytes=(folder / "0.faces").stat().st_size
    )
    measured = evaluate(
        folder,
        scene,
        reference.resolve(),
        "lucy-room",
        meta=meta,
        drawing=dict(vertices=vertices, faces=faces),
        texture="0.rgba16f",
    )
    return {k: measured[k] for k in ("floor", "sculpture")}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("atlas", type=Path)
    parser.add_argument("--lucy", nargs=3, metavar=("PACKAGE", "EXPORTED_FIXTURE", "CYCLES_DIR"), type=Path)
    parser.add_argument("--output", type=Path, help="write the report as JSON")
    args = parser.parse_args()
    report = summarize(args.atlas)
    if args.lucy:
        report["cycles"] = compare_lucy(args.atlas, *args.lucy)
    payload = json.dumps(report, indent=2, allow_nan=False)
    if args.output:
        args.output.write_text(payload + "\n", encoding="utf-8")
    else:
        print(payload, flush=True)
    if args.lucy and sys.platform == "win32":
        # The pinned bpy 4.2 wheel can crash during Python teardown on Windows.
        os._exit(0)
