#include "raster_vertex.hlsli"
struct Models { float4 current[3]; float4 previous[3]; float4 frame; };
cbuffer Page : register(b1,space0) { Models transforms[64]; };
struct Range { uint4 start; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Range> batch : register(b7,space0);
cbuffer Views : register(b0,space0) {
    row_major float4x4 now;
    row_major float4x4 before;
};
struct Vertex {
    BISTRO_LOCATION(0) float3 pos:TEXCOORD0;
    BISTRO_LOCATION(1) float3 old:TEXCOORD1;
};
struct Output {
    BISTRO_LOCATION(0) float4 previous:TEXCOORD0;
    BISTRO_LOCATION(1) float4 current:TEXCOORD1;
    BISTRO_LOCATION(2) nointerpolation float3 extent:TEXCOORD2;
    float4 clip:SV_Position;
};
// Match the ordered model transform in transforms.hlsli, including
// cancellation of large values, for exact equality with the scene depth.
float3 world(float4 a,float4 b,float4 c,float3 p) {
    precise float3 x=float3(a.x,b.x,c.x)*p.x;
    precise float3 y=float3(a.y,b.y,c.y)*p.y;
    precise float3 z=float3(a.z,b.z,c.z)*p.z;
    precise float3 w=((x+y)+z)+float3(a.w,b.w,c.w);
    return w;
}
Output main(Vertex v, uint instance : SV_InstanceID){
    // Keep arbitrary instance IDs and inline arguments within the bound page.
    Models models = transforms[min(batch.start.x + instance, 63u)];
    Output o;
    o.clip=project_vertex(now,world(models.current[0],models.current[1],models.current[2],v.pos));
    o.current=o.clip;
    o.previous=project_vertex(before,world(models.previous[0],models.previous[1],models.previous[2],v.old));
#ifndef __spirv__
    o.previous.y=-o.previous.y;
    o.current.y=-o.current.y;
#endif
    o.extent=models.frame.xyz;
    return o;
}
