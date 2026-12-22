#ifndef BISTRO_RASTER_ABI_HLSLI
#define BISTRO_RASTER_ABI_HLSLI

#ifdef __spirv__
#define BISTRO_LOCATION(n) [[vk::location(n)]]
#else
#define BISTRO_LOCATION(n)
#endif

// A zero code selects ordinary UVs. An atlas carries a square side in
// cells and a pair of four-bit coordinates. The tile contains all mips
// and its own gutter, so no sampler state or derivative adjustment is needed.
float2 atlas_uv(float2 uv, uint code) {
    if (code == 0u) return uv;
    float2 cell = float2(code & 15u, (code >> 4u) & 15u);
    return (uv + cell) / float(max(code >> 8u, 1u));
}

// Normalised XZ unit patch. The four five-bit weights survive packing
// in both a float transform lane and the compact shadow placement.
void transform_patch(inout float3 position, inout float2 uv, uint weights) {
    float2 p = position.xz;
    float4 corners = float4(weights & 31u, (weights >> 5u) & 31u,
                            (weights >> 10u) & 31u, (weights >> 15u) & 31u);
    precise float2 rows = lerp(corners.xz, corners.yw, p.x);
    precise float w = lerp(rows.x, rows.y, p.y) * (1. / 31.);
    precise float y = uv.x + (position.y - uv.x) * w;
    position.y = w <= 0. ? uv.x : (w >= 1. ? position.y : y);
    uint cell = asuint(uv.y) - 0x00800000u;
    if ((weights & 0x100000u) != 0u) {
        uv = float2((cell >> 18u) & 63u, (cell >> 24u) & 63u) * float2(2.,1.) / 63.;
    } else {
        float width = float(((cell >> 12u) & 63u) + 1u);
        uv = (float2(cell & 63u, (cell >> 6u) & 63u) + p) / width;
        uv.y = 1. - uv.y;
    }
}

// Terrain uses the parent height and planar UV scale stored in UV0.
// Negative codes address a vegetation atlas. Keep depth, color and
// reconstruction in lockstep at geometry LOD transitions.
void transform_mesh_uv(inout float3 position, inout float2 uv, float morph) {
    if (morph >= 3.) {
        transform_patch(position, uv, uint((morph - 3.) * 1048576.));
    } else if (morph >= 1.) {
        position.y = lerp(position.y,uv.x,morph-1.);
        uv = position.xz*uv.y;
    } else if (morph < 0.) {
        uv = atlas_uv(uv, uint(min(-morph, 4351.)));
    }
}

// The CPU stores columns consecutively. They are indexed as rows in HLSL,
// so matrix products in this file's consumers use mul(vector, matrix).
struct CameraData {
    row_major float4x4 view_projection;
    float4 eye;
    float4 light_direction;
    float4 light_color; // RGB lux; w sign selects projection, magnitude is scene pre-exposure
    float4 environment; // strength, inverse-yaw input radians, specular max LOD, positive W enables shadows; abs(W)>=2 encodes local probe mode and scenario blend
    row_major float4x4 shadow_view_projection[4];
    float4 shadow_splits;
    float4 shadow_texel_world;
    float4 shadow_depth_scale;
    float4 camera_forward_blend;
    float4 shadow_bias; // receiver constant/slope/normal offset in world-texel units
};

// Zero is the unscaled perspective projection in existing low-level camera buffers.
float scene_gain(float projection_gain) {
    return projection_gain == 0.0 ? 1.0 : abs(projection_gain);
}

struct MaterialData {
    float4 base_factor;
    float4 emissive_normal_scale;
    float4 metallic_roughness_occlusion_cutoff;
    uint4 flags;
};

#endif
