"""Apply solar.json to the locally installed Namaqualand reference levels in UE."""
import json
import math
import os
from pathlib import Path

import unreal as ue


FOLDER = "/Game/NamaqualandSolar"
LEVELS = ["/Game/Photometry39z5/WalkSky", "/Game/Photometry39z5/AnchorsSky",
          "/Game/ContactGeometry/WalkExact", "/Game/ContactGeometry/AnchorsExact",
          "/Game/RbzaVista/Vista"]
assets = ue.EditorAssetLibrary
tools = ue.AssetToolsHelpers.get_asset_tools()


def import_cube(path):
    task = ue.AssetImportTask()
    task.filename = str(path)
    task.destination_path = FOLDER
    task.automated = True
    task.replace_existing = True
    task.save = True
    tools.import_asset_tasks([task])
    cube = assets.load_asset(FOLDER + "/" + path.stem)
    if not isinstance(cube, ue.TextureCube):
        raise ValueError(f"Expected HDR cubemap from {path}")
    cube.set_editor_property("max_texture_size", 4096)
    cube.set_editor_property("compression_settings", ue.TextureCompressionSettings.TC_HDR)
    cube.set_editor_property("srgb", False)
    cube.set_editor_property("filter", ue.TextureFilter.TF_BILINEAR)
    assets.save_loaded_asset(cube)
    return cube


def display_material(texture, scale):
    lib = ue.MaterialEditingLibrary
    name = "M_RoglandDisplay"
    path = FOLDER + "/" + name
    mat = (assets.load_asset(path) if assets.does_asset_exist(path) else
           tools.create_asset(name, FOLDER, ue.Material, ue.MaterialFactoryNew()))
    lib.delete_all_material_expressions(mat)
    mat.set_editor_property("two_sided", True)
    mat.set_editor_property("shading_model", ue.MaterialShadingModel.MSM_UNLIT)
    mat.set_editor_property("is_sky", True)
    view = lib.create_material_expression(mat, ue.MaterialExpressionCameraVectorWS)
    rotate = lib.create_material_expression(mat, ue.MaterialExpressionCustom)
    pin = ue.CustomInput()
    pin.set_editor_property("input_name", "V")
    rotate.set_editor_property("inputs", [pin])
    rotate.set_editor_property("code", "return float3(-V.y, V.x, -V.z);")
    sample = lib.create_material_expression(mat, ue.MaterialExpressionTextureSample)
    sample.set_editor_property("texture", texture)
    sample.set_editor_property("sampler_type", ue.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    multiply = lib.create_material_expression(mat, ue.MaterialExpressionMultiply)
    multiply.set_editor_property("const_b", scale)
    assert lib.connect_material_expressions(view, "", rotate, "V")
    assert lib.connect_material_expressions(rotate, "", sample, "UVs")
    assert lib.connect_material_expressions(sample, "RGB", multiply, "A")
    assert lib.connect_material_property(multiply, "", ue.MaterialProperty.MP_EMISSIVE_COLOR)
    lib.recompile_material(mat)
    assets.save_loaded_asset(mat)
    return mat


def apply_level(path, recipe, material, lighting):
    levels = ue.get_editor_subsystem(ue.LevelEditorSubsystem)
    if not levels.load_level(path):
        raise RuntimeError(f"Cannot load {path}")
    actors = ue.get_editor_subsystem(ue.EditorActorSubsystem).get_all_level_actors()
    sun, = [a for a in actors if isinstance(a, ue.DirectionalLight)]
    sky, = [a for a in actors if isinstance(a, ue.SkyLight)]
    dome, = [a for a in actors if a.get_actor_label() == "Rogland Sky"]
    sun.modify()
    sun.light_component.modify()
    x, up, z = recipe["sun_direction"]
    sun.set_actor_rotation(ue.Rotator(pitch=math.degrees(math.asin(-up)),
                                      yaw=math.degrees(math.atan2(-z, -x)), roll=0), False)
    component = sun.light_component
    component.set_editor_property("use_temperature", False)
    component.set_light_color(ue.LinearColor(*recipe["sun_color"], 1), True)
    tint = component.get_light_color()
    color = [tint.r, tint.g, tint.b]
    # UE multiplies its color directly, while Sashiko normalizes color to unit Y.
    y = sum(c*w for c, w in zip(color, [0.2126, 0.7152, 0.0722]))
    component.set_intensity(recipe["sun_lux"] / y)
    sky.modify()
    skylight = sky.light_component
    skylight.modify()
    skylight.set_editor_property("real_time_capture", False)
    skylight.set_editor_property("source_type", ue.SkyLightSourceType.SLS_SPECIFIED_CUBEMAP)
    skylight.set_editor_property("cubemap", lighting)
    skylight.set_editor_property("source_cubemap_angle", 270.)
    skylight.set_editor_property("lower_hemisphere_is_black", False)
    skylight.set_light_color(ue.LinearColor(1, 1, 1, 1))
    skylight.set_intensity(recipe["lighting_sky"]["scale"])
    dome.modify()
    dome.static_mesh_component.modify()
    dome.static_mesh_component.set_material(0, material)
    skylight.recapture_sky()
    if not levels.save_current_level():
        raise RuntimeError(f"Cannot save {path}")
    ray = sun.get_actor_forward_vector()
    if max(abs(a+b) for a, b in zip([ray.x, ray.y, ray.z], [x, z, up])) > 1e-5:
        raise ValueError("Directional light disagrees with HDR solar direction")
    return dict(rays_ue=[ray.x, ray.y, ray.z], tint=color, intensity=component.intensity,
                sky=skylight.cubemap.get_path_name(), cube_angle=skylight.source_cubemap_angle)


def main():
    path = Path(os.environ["SASHIKO_NAMAQUALAND_SOLAR"]).resolve()
    recipe = json.loads(path.read_text(encoding="utf8"))
    display, lighting = [import_cube(path.parent / Path(recipe[key]["data"]).with_suffix(".hdr"))
                         for key in ("backdrop", "lighting_sky")]
    material = display_material(display, recipe["backdrop"]["scale"])
    installed = [level for level in LEVELS if assets.does_asset_exist(level)]
    if not installed:
        raise RuntimeError("No Namaqualand reference levels in this project")
    results = {p: apply_level(p, recipe, material, lighting) for p in installed}
    (path.parent / "ue-settings.json").write_text(json.dumps(results, indent=2))
    ue.log("NAMAQUALAND_SOLAR_SAVED " + ", ".join(installed))


if __name__ == "__main__":
    main()
