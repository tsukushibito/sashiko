#ifndef BISTRO_SURFACE_HLSLI
#define BISTRO_SURFACE_HLSLI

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
    // Local shading state. Keep incident light separate from material emission.
    float3 baked_incident;
    bool lightmapped_reflection;
    float sky_visibility;
};

#endif
