"""Per-frame GPU accounting shared by the Terrain Lab reports."""
from collections import Counter

AO_PASSES = ("post_horizon.comp", "post_occlude.comp")
SSR_PASSES = ("post_zpair.comp", "post_zreduce.comp", "post_trace.comp", "post_reflect.comp")
SHARED = "shared receiver depth"
DEDICATED = "virtual shadow receivers"
MARK = "mark virtual shadow receivers"
ATLAS = "update virtual shadow atlas"
PACK = "pack virtual shadow table"
RECEIVER_TRANSFORMS = "virtual shadow receiver transforms"
FOLIAGE_PREFIX = "foliage.path."


def foliage_paths(counters):
    """Count selections across views. Older captures and bare frames have none."""
    return {key.removeprefix(FOLIAGE_PREFIX): count for key, count in counters.items()
            if key.startswith(FOLIAGE_PREFIX)}


def pass_group(name, in_vsm=False):
    if name == "scene_opaque":
        return name
    if name in (SHARED, DEDICATED, "meadow receiver depth", "scene_depth", "scene_depth_recovered",
                "receiver camera", RECEIVER_TRANSFORMS):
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
    projection = 0
    for name, ns in intervals:
        passes[name] += ns
        # Texture feedback also uploads a camera projection. Only receiver
        # transform uploads can intervene before a dedicated depth draw.
        if projection and name != RECEIVER_TRANSFORMS:
            groups["depth" if name == DEDICATED else "other"] += projection
            projection = 0
        if name == "camera projection":
            projection = ns
            continue
        if name in (SHARED, DEDICATED):
            in_vsm = True
        groups[pass_group(name, in_vsm)] += ns
        if name == PACK:
            in_vsm = False
    groups["other"] += projection
    return groups, passes


def raster_time(groups):
    return groups["depth"] + groups["foliage"] + groups["shadows"] + groups["scene_opaque"]
