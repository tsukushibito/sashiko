"""Prepare Namaqualand shaders before reviewing the inventories and building the viewer."""
import argparse
import json
from pathlib import Path
import sys
import tempfile

repo = Path(__file__).resolve().parents[5]
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import scene_shaders


def prepare(scene, staging):
    package = json.loads((scene / "scene.json").read_bytes())
    settings = package["settings"]
    baked = bool(package.get("baked"))
    agx = (scene / "agx-base.rgba16f").is_file()
    template = repo / "verification/scenes/renderer/shader-profiles/namaqualand.json"
    profile = json.loads(template.read_bytes())
    for target in profile["targets"]:
        for geometry in target["settings"]["geometry"]:
            geometry["lightmaps"] = baked
        fxaa = settings.get("fxaa", False)
        target["settings"].update(display_fxaa=[fxaa], capture_fxaa=[fxaa],
                                  display_curves=["agx" if agx else "neutral"],
                                  virtual_shadows=settings.get("virtual_shadows", False))
    profile_path = staging / "shader-profile.json"
    profile_path.write_text(json.dumps(profile), encoding="utf-8")
    scene_shaders.prepare(["cargo", "run", "--locked", "-p", "sashiko-asset-cook", "--"],
                          scene, profile_path, ("d3d12", "vulkan"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scene) as staging:
        prepare(args.scene.resolve(), Path(staging).resolve())
