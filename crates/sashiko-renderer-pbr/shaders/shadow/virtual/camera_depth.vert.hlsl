#include "raster_vertex.hlsli"

cbuffer Projection : register(b0) { row_major float4x4 clip_from_world; };
struct Transform { float4 model[3]; uint mirrored; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Transform> placement : register(b7);

struct Vertex {
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(0) float2 uv : TEXCOORD0;
#endif
#ifndef SASHIKO_NO_PARITY
    BISTRO_LOCATION(1) nointerpolation uint mirrored : TEXCOORD1;
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(2) float2 uv1 : TEXCOORD2;
#endif
    float4 clip : SV_Position;
};
Vertex main(BISTRO_LOCATION(0) float3 position : TEXCOORD0
    , BISTRO_LOCATION(3) float2 uv : TEXCOORD3
#ifdef SASHIKO_UV1
    , BISTRO_LOCATION(5) float2 uv1 : TEXCOORD5
#endif
) {
    bool is_patch = (placement.mirrored & 0x80000000u) != 0u;
    if (is_patch) transform_patch(position, uv, placement.mirrored >> 1u);
    float4 local_position = float4(position, 1.0);
    float3 world = float3(dot(local_position, placement.model[0]), dot(local_position, placement.model[1]),
                          dot(local_position, placement.model[2]));
    Vertex v;
#ifndef SASHIKO_NO_UV0
    v.uv = is_patch ? uv : atlas_uv(uv, placement.mirrored >> 1u);
#endif
#ifdef SASHIKO_UV1
    v.uv1 = uv1;
#endif
#ifndef SASHIKO_NO_PARITY
    v.mirrored = placement.mirrored & 1u;
#endif
    v.clip = project_vertex(clip_from_world, world);
    return v;
}
