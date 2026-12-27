#ifndef BISTRO_SURFACE_HLSLI
#define BISTRO_SURFACE_HLSLI

#ifdef SASHIKO_LEAF_CARDS
static const uint GRASS_LEAF = 1u;
static const uint GRASS_PLUME = 2u;
#endif

struct Surface {
    float3 base_color;
    float3 normal;
    float3 geometric_normal;
    float3 emissive;
    float metallic;
    float roughness;
    uint diffuse_model;
    float diffuse_roughness;
    float occlusion;
    bool leaf_cluster;
    float transmission;
#ifdef SASHIKO_LEAF_CARDS
    // Local only. A zero kind preserves the outward-facing tree canopy.
    uint grass_kind;
    float overhead;
    // 1 for a resolved spray, 2 for a filtered view of a whole crown.
    uint woodland;
    // Visible mean fibre vector (length = coherence), needle coverage
    // within the cutout. Zero for non-conifer materials.
    float4 needle;
#endif
    // Local shading state. Keep incident light separate from material emission.
    float3 baked_incident;
    bool lightmapped_reflection;
    float sky_visibility;
};

#endif
