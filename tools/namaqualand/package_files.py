"""Project display assets used by the standard scene viewer."""

import json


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
