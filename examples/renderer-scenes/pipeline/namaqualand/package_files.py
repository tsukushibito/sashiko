"""Project display assets used by the standard scene viewer."""

import json


# Meshes with an independent material UV1 retain the leading position,
# normal, tangent and UV0 attributes and append a float pair.
MESH_STRIDES = {b"RMESH001": 48, b"RMESH002": 56}


def display_files(directory):
    recipe = directory / "display.json"
    if recipe.is_file():
        settings = json.loads(recipe.read_bytes())
        yield recipe
        if settings.get("curve") == "agx":
            lut = directory / "agx-base.rgba16f"
            if not lut.is_file():
                raise FileNotFoundError(lut)
            yield lut


def references(value):
    if isinstance(value, dict):
        if "hash" in value and "size" in value:
            yield value["hash"], value["size"]
        else:
            for item in value.values():
                yield from references(item)
    elif isinstance(value, list):
        for item in value:
            yield from references(item)


def source_primitives(model):
    """Follow the flat exported section in the cooker's first-use order."""
    seen = set()
    for node in model["scenes"][model.get("scene", 0)]["nodes"]:
        mesh = model["nodes"][node]["mesh"]
        if mesh in seen:
            continue
        seen.add(mesh)
        for primitive in model["meshes"][mesh]["primitives"]:
            yield mesh, primitive
