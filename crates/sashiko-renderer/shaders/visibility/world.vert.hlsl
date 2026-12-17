#include "world.hlsli"
StructuredBuffer<Plant> instances : register(t1);
StructuredBuffer<uint> ids : register(t2);
#ifdef WORLD_MOTION
struct OldWorld { float4 columns[4]; float4 eye_wind; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<OldWorld> prior : register(b7, space0);
#endif

#include "world_card.hlsli"
#ifdef WORLD_IDS
struct DrawID { uint base; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<DrawID> draw_id : register(b7, space0);
#endif
WorldPixel main(float3 v : TEXCOORD0, uint instance : SV_InstanceID) {
    uint bin=asuint(v.z)&(WORLD_BINS-1u);
    uint entry=ids[WORLD_HEADER_WORDS+WORLD_CAPACITY*bin+(instance&(WORLD_CAPACITY-1u))];
    uint id=entry&(WORLD_CAPACITY-1u);
    Plant p=instances[id];
    // Use exactly the same ordered projection for the depth-equal pass.
    precise float4 clip=project(deform(p,v,bin,eye_time.xyz,tuning.z));
    WorldPixel o;
#ifdef WORLD_MOTION
    float3 old=deform(p,v,bin,prior.eye_wind.xyz,prior.eye_wind.w);
    o.current=clip;
    o.previous=prior.columns[0]*old.x+prior.columns[1]*old.y+prior.columns[2]*old.z+prior.columns[3];
    uint reset=uint(clamp(tuning.y,0.,65535.));
    o.extent=float3(screen.xy,(reset & (1u << (id/WORLD_BLOCK_SIZE)))==0u ? 1. : 0.);
#endif
#ifndef __spirv__
    clip.y=-clip.y;
#endif
    o.position=clip;
#ifdef WORLD_IDS
    o.id=uint2(draw_id.base|(id&1023u), ((id>>10u)<<4u)|(bin<<2u));
#endif
    o.uv=v.xy;
    o.color=float4(p.albedo.rgb*light.rgb,float(bin>>1));
    float coverage=float((entry>>WORLD_COVERAGE_SHIFT)&255u)/255.;
    o.fade=float3(p.group.w<0.?-coverage:coverage,float((entry>>WORLD_DETAIL_SHIFT)&255u)/255.+float(bin&1u)*2.,tuning.w);
    return o;
}
