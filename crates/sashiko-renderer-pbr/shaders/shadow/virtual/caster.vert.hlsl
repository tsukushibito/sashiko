#include "raster_abi.hlsli"
#include "grid.hlsli"

StructuredBuffer<uint4> slots : register(t2);
StructuredBuffer<uint> caster_list : register(t3);
struct Placement {
    float4 model[3];
    uint mirrored;
};
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Placement> placement : register(b7);

struct Vertex {
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(0) float2 uv : TEXCOORD0;
#endif
    BISTRO_LOCATION(1) nointerpolation uint tile : TEXCOORD1;
#ifndef SASHIKO_NO_PARITY
    BISTRO_LOCATION(2) nointerpolation uint mirrored : TEXCOORD2;
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(3) float2 uv1 : TEXCOORD3;
#endif
    float4 clip : SV_Position;
#if !defined(__spirv__) || defined(VSM_CLIP_TILE)
    float4 tile_planes : SV_ClipDistance0;
#endif
};

Vertex main(BISTRO_LOCATION(0) float3 pos : TEXCOORD0,
#ifdef VSM_MESHLETS
            uint vertex : SV_VertexID,
#endif
            BISTRO_LOCATION(3) float2 uv : TEXCOORD3,
#ifdef SASHIKO_UV1
            BISTRO_LOCATION(5) float2 uv1 : TEXCOORD5,
#endif
            uint instance : SV_InstanceID) {
    Vertex v;
    bool is_patch = (placement.mirrored & 0x80000000u) != 0u;
    if (is_patch) transform_patch(pos, uv, placement.mirrored >> 1u);
    // Only the standard caster consumes light-space coverage. Projected
    // material layouts retain their existing atlas and parity contract.
#if !defined(SASHIKO_NO_UV0) && !defined(SASHIKO_UV1) && !defined(SASHIKO_NO_PARITY) && !defined(SASHIKO_NO_TANGENT)
    v.uv = is_patch ? uv : atlas_uv(uv, (placement.mirrored & 65535u) >> 1u);
    v.tile = 0;
    v.mirrored = placement.mirrored & (is_patch ? 1u : 0xffff0001u);
#else
#ifndef SASHIKO_NO_UV0
    v.uv = is_patch ? uv : atlas_uv(uv, placement.mirrored >> 1u);
#endif
#ifdef SASHIKO_UV1
    v.uv1 = uv1;
#endif
    v.tile = 0;
#ifndef SASHIKO_NO_PARITY
    v.mirrored = placement.mirrored & 1u;
#endif
#endif
#if !defined(__spirv__) || defined(VSM_CLIP_TILE)
    v.tile_planes = -1.0;
#endif
    v.clip = float4(2.0, 2.0, 1.0, 1.0);
    if (instance >= VSM_CAPACITY) return v;
    uint slot;
#ifdef VSM_MESHLETS
    // A group holds up to 32 ranges. Vertex blocks are aligned to 64
    // vertices. Overflow and the split-only control use the parent list.
    uint base = 1024 + ((vertex >> 6) & 31) * 32;
    if (caster_list[base] <= 62) {
        if (instance >= 62) return v;
        uint pair = caster_list[base + 1 + instance / 2];
        slot = (pair >> (16 * (instance & 1))) & 0xffff;
    } else
#endif
    {
        slot = caster_list[1 + instance];
    }
    if (slot >= VSM_CAPACITY) return v;
    uint4 owner = slots[slot];
    if (owner.x == 0 || owner.x > 8 || owner.w == 0) return v;
    uint level = owner.x - 1;
    float4 local_position = float4(pos, 1.0);
    float3 world = float3(dot(local_position, placement.model[0]), dot(local_position, placement.model[1]),
                          dot(local_position, placement.model[2]));
    float2 light_uv = float2(dot(light_x.xyz, world), dot(light_y.xyz, world));
    float2 local_uv = light_uv * (25.0 / float(1u << level)) - float2(asint(owner.yz));
    float2 xy = (virtual_tile_origin(slot) + VSM_GUTTER + local_uv * 128.0) / 2048.0 - 1.0;
#ifndef __spirv__
    xy.y = -xy.y;
#endif
#if !defined(__spirv__) || defined(VSM_CLIP_TILE)
    // Clip before rasterization. Keep one extra texel for derivative helpers;
    // the fragment shader still enforces the exact physical tile boundary.
    float2 tile_pixel = VSM_GUTTER + local_uv * 128.0;
    v.tile_planes = float4(tile_pixel + 1.0, VSM_TILE + 1.0 - tile_pixel);
#endif
    v.tile = slot;
    v.clip = float4(xy, dot(float4(world, 1.0), depth_plane), 1.0);
    return v;
}
