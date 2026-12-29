"""Per-frame GPU accounting shared by the Terrain Lab reports."""
from collections import Counter

AO_PASSES = ("post_horizon.comp", "post_occlude.comp")
SSR_PASSES = ("post_zpair.comp", "post_zreduce.comp", "post_trace.comp", "post_reflect.comp")
SHARED = "shared receiver depth"
DEDICATED = "virtual shadow receivers"
MARK = "mark virtual shadow receivers"
ATLAS = "update virtual shadow atlas"
PACK = "pack virtual shadow table"
FOLIAGE_PATHS = {
    1: "early", 2: "split_late", 3: "forward_local", 4: "forward_fill",
    5: "forward_other", 6: "visibility",
}


def foliage_path(row):
    # Older captures and frames with no meadow have no selection to report.
    code = row.get("counters", {}).get("foliage.path")
    if code:
        return FOLIAGE_PATHS.get(code, f"unknown_{code}")
    return None


def pass_group(name, in_vsm=False):
    if name == "scene_opaque":
        return name
    if name in (SHARED, DEDICATED, "meadow receiver depth", "scene_depth", "scene_depth_recovered",
                "receiver camera", "virtual shadow receiver transforms"):
        return "depth"
    if name == "meadow surfaces":
        return "foliage"
    if name.startswith("water "):
        return "water_layer"
    if "DDGI" in name:
        return "ddgi"
    if "motion" in name.lower() or "temporal" in name.lower():
        return "temporal"
    if in_vsm or "shadow" in name:
        return "shadows"
    if "froxel" in name or name == "fog volumes":
        return "fog"
    if name in AO_PASSES or name in SSR_PASSES:
        return "ao_ssr"
    if "particle" in name or "vfx" in name.lower():
        return "vfx"
    return "other"


def frame_passes(intervals):
    """Group in graph order, before merging repeated names.

    VSM includes the fog page requests, caster culling and indirect template
    upload. Other passes also upload indirect templates outside that sequence.
    """
    groups, passes = Counter(), Counter()
    in_vsm = False
    for name, ns in intervals:
        if name in (SHARED, DEDICATED):
            in_vsm = True
        groups[pass_group(name, in_vsm)] += ns
        passes[name] += ns
        if name == PACK:
            in_vsm = False
    return groups, passes


def raster_time(groups):
    return groups["depth"] + groups["foliage"] + groups["shadows"] + groups["scene_opaque"]
