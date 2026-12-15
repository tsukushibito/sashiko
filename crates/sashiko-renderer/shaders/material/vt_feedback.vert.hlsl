#include "raster_vertex.hlsli"

cbuffer Projection : register(b0) { row_major float4x4 clip_from_world; };
struct Placement {
    float4 model[3];
    uint4 page;
    float4 uv_transform;
    float2 scale;
};
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Placement> placement : register(b7);

struct Vertex {
    BISTRO_LOCATION(0) float2 uv : TEXCOORD0;
    BISTRO_LOCATION(1) nointerpolation uint4 page : TEXCOORD1;
    BISTRO_LOCATION(2) nointerpolation float2 scale : TEXCOORD2;
    float4 clip : SV_Position;
};
Vertex main(BISTRO_LOCATION(0) float3 position : TEXCOORD0, BISTRO_LOCATION(3) float2 uv : TEXCOORD3) {
    float4 p = float4(position, 1.0);
    float3 world = float3(dot(p, placement.model[0]), dot(p, placement.model[1]), dot(p, placement.model[2]));
    Vertex v;
    v.clip = project_vertex(clip_from_world, world);
    v.uv = uv * placement.uv_transform.xy + placement.uv_transform.zw;
    v.page = placement.page;
    v.scale = placement.scale;
    return v;
}
