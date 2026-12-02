"""Stage the shared opaque triangles and a minimal O3DE 26.10 level in a local project."""

import argparse
import copy
import json
import sqlite3
import uuid
from pathlib import Path

import numpy as np


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2), encoding="utf-8")


def model(project, fixture):
    triangles = np.fromfile(fixture / "triangles.bin", "<f4").reshape(-1, 3, 3)
    normal = np.fromfile(fixture / "world.bin", "<f4").reshape(-1, 2, 4)[:, 0, :3]
    positions = triangles.reshape(-1, 3)
    normals = np.repeat(normal, 3, axis=0)
    # Provide the UV0 and tangent streams required by StandardPBR.
    uv = np.tile(np.array([[0, 0], [1, 0], [0, 1]], "<f4"), (len(triangles), 1))
    idx = np.arange(len(positions), dtype="<u4")
    assets = project / "Assets/Measurement"
    assets.mkdir(parents=True, exist_ok=True)
    views, accessors = [], []
    with (assets / "Sponza.bin").open("wb") as f:
        for data, kind, dtype in [
            (positions, "VEC3", 5126),
            (normals, "VEC3", 5126),
            (uv, "VEC2", 5126),
            (idx, "SCALAR", 5125),
        ]:
            views.append(dict(buffer=0, byteOffset=f.tell(), byteLength=data.nbytes))
            accessors.append(
                dict(
                    bufferView=len(views) - 1,
                    componentType=dtype,
                    count=len(data),
                    type=kind,
                )
            )
            f.write(data.tobytes())
        length = f.tell()
    accessors[0].update(
        min=positions.min(axis=0).tolist(), max=positions.max(axis=0).tolist()
    )
    write_json(
        assets / "Sponza.gltf",
        dict(
            asset={"version": "2.0"},
            scene=0,
            scenes=[{"nodes": [0]}],
            nodes=[dict(mesh=0)],
            meshes=[
                dict(
                    name="Sponza",
                    primitives=[
                        dict(
                            attributes={"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2},
                            indices=3,
                            material=0,
                        )
                    ],
                )
            ],
            materials=[
                dict(
                    name="Neutral",
                    pbrMetallicRoughness=dict(
                        baseColorFactor=[0.6, 0.6, 0.6, 1],
                        metallicFactor=0,
                        roughnessFactor=1,
                    ),
                )
            ],
            buffers=[dict(uri="Sponza.bin", byteLength=length)],
            bufferViews=views,
            accessors=accessors,
        ),
    )


def level(project, batched):
    # The portable generic launcher omits the optional Gem from its baked target list.
    modules = {
        "O3DE": {
            "Gems": {
                "DiffuseProbeGrid": {
                    "Targets": {
                        "DiffuseProbeGrid.Editor": {
                            "Modules": ["DiffuseProbeGrid.Editor.dll"]
                        }
                    }
                }
            }
        }
    }
    for specialization in (
        "editor",
        "assetbuilder",
        "assetprocessorbatch",
        "assetprocessor",
    ):
        write_json(project / f"Registry/ddgimeasure.{specialization}.setreg", modules)
    folder = {
        "watch": "@ENGINEROOT@/Gems/DiffuseProbeGrid/Assets",
        "recursive": 1,
        "order": 100,
    }
    write_json(
        project / "Registry/ddgimeasure.setreg",
        {
            "Amazon": {
                "AssetProcessor": {"Settings": {"ScanFolder ProbeGridAssets": folder}}
            }
        },
    )
    db = sqlite3.connect(project / "Cache/assetdb.sqlite")
    row = db.execute(
        """SELECT s.SourceGuid,p.SubID,p.ProductName FROM Products p JOIN Jobs j ON p.JobPK=j.JobID
                       JOIN Sources s ON j.SourcePK=s.SourceID WHERE p.ProductName LIKE '%measurement/sponza.gltf.azmodel'"""
    ).fetchone()
    if not row:
        raise ValueError(
            "Process the model with AssetProcessorBatch before generating the level"
        )
    guid, sub, hint = row
    asset = dict(
        assetId=dict(guid="{" + str(uuid.UUID(bytes=guid)).upper() + "}", subId=sub),
        assetHint=hint.removeprefix("pc/"),
    )
    start = json.loads((project / "Levels/start/start.prefab").read_bytes())
    source = next(
        e
        for e in start["Entities"].values()
        if any("EditorMeshComponent" in c["$type"] for c in e["Components"].values())
    )
    root = copy.deepcopy(start["ContainerEntity"])
    root["Name"] = "SponzaDDGI"
    entities = {}

    def add(name, pos, components):
        e = copy.deepcopy(source)
        e["Id"] = name
        e["Name"] = name
        e["Components"] = {
            k: c
            for k, c in e["Components"].items()
            if c["$type"].split()[-1]
            in (
                "TransformComponent",
                "EditorEntitySortComponent",
                "EditorOnlyEntityComponent",
                "EditorEntityIconComponent",
                "EditorLockComponent",
                "EditorVisibilityComponent",
                "EditorInspectorComponent",
                "EditorDisabledCompositionComponent",
                "EditorPendingCompositionComponent",
            )
        }
        for c in e["Components"].values():
            if c["$type"].endswith(" TransformComponent"):
                c["Parent Entity"] = root["Id"]
                c["Transform Data"] = {"Translate": pos}
                if name == "Sponza":
                    c["Transform Data"]["Rotate"] = [0, 0, 180]
            c.pop("Child Entity Order", None)
        for i, (kind, params) in enumerate(components):
            e["Components"][f"Added{i}"] = {"$type": kind, "Id": 1000 + i, **params}
        entities[name] = e

    add(
        "Sponza",
        [0, 0, 0],
        [
            (
                "AZ::Render::EditorMeshComponent",
                {"Controller": {"Configuration": {"ModelAsset": asset}}},
            )
        ],
    )
    for i, x in enumerate([-4.739024, 2.899622]):
        add(
            "Panel" + str(i),
            [x, 0.559192, 10.431109],
            [
                (
                    "{E8E60770-40E9-426F-B134-3964BF8BDD84} EditorQuadShapeComponent",
                    {"QuadShape": {"Configuration": {"Width": 5.0, "Height": 1.0}}},
                ),
                (
                    "AZ::Render::EditorAreaLightComponent",
                    {
                        "Controller": {
                            "Configuration": {
                                "LightType": 4,
                                "Color": [1, 1, 1, 1],
                                "IntensityMode": 3,
                                "Intensity": 16.0,
                                "LightEmitsBothDirections": True,
                                "Affects GI": True,
                                "AttenuationRadiusMode": 1,
                                "AttenuationRadius": 100.0,
                            }
                        }
                    },
                ),
            ],
        )
    add(
        "MeasurementCamera",
        [-8.5, 4.0, 2.1],
        [
            (
                "{CA11DA46-29FF-4083-B5F6-E02C3A8C3A3D} EditorCameraComponent",
                {"Controller": {"Configuration": {"Field of View": 60.0608636}}},
            )
        ],
    )
    dims = [36.0, 30.0, 24.0]
    rays, period = (0, 7) if batched else (1, 1)
    config = dict(
        NumRaysPerProbe=rays,
        ProbeSpacing=[1.5] * 3,
        Extents=dims,
        FrameUpdateCount=period,
        Scrolling=True,
        EditorMode=0,
        RuntimeMode=0,
    )
    add(
        "Grid",
        [-8.5, 4.0, 2.1],
        [
            (
                "EditorBoxShapeComponent",
                {"BoxShape": {"Configuration": {"Dimensions": dims}}},
            ),
            (
                "{F80086E1-ECE7-4E8C-B727-A750D10F7D83} EditorDiffuseProbeGridComponent",
                {
                    "Controller": {"Configuration": config},
                    "scrolling": True,
                    "frameUpdateCount": period,
                    "numRaysPerProbe": rays,
                    "probeSpacingX": 1.5,
                    "probeSpacingY": 1.5,
                    "probeSpacingZ": 1.5,
                    "edgeBlendIbl": False,
                },
            ),
        ],
    )
    for c in root["Components"].values():
        if "Child Entity Order" in c:
            c["Child Entity Order"] = list(entities)
    write_json(
        project / "Levels/SponzaDDGI/SponzaDDGI.prefab",
        dict(ContainerEntity=root, Entities=entities),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["model", "level"])
    p.add_argument("project", type=Path)
    p.add_argument("fixture", type=Path)
    p.add_argument(
        "--batched",
        action="store_true",
        help="144 rays/probe and one seventh of the probes per frame",
    )
    a = p.parse_args()
    model(a.project, a.fixture) if a.action == "model" else level(a.project, a.batched)
