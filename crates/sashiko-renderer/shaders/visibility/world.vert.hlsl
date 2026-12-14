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

float3 deform(Plant p, float3 v, uint bin, float3 eye, float wind) {
    float3 root=p.base_height.xyz;
    float2 side=float2(eye.z-root.z,root.x-eye.x);
    side=dot(side,side)>.00001?normalize(side):float2(1,0);
    uint layer=(asuint(v.z)>>2)&3u;
    // Two oblique cards. A plane perpendicular to a camera-facing card
    // would be edge-on at its pivot and contribute no visible silhouette.
    if ((bin&1u)==0)
        side=.819152*side+(layer==1?.573576:-.573576)*float2(-side.y,side.x);
    float width=p.width_sway_range_kind.x;
    float3 pos=root+float3(side.x*width*v.x,p.base_height.w*v.y,side.y*width*v.x);
    pos.x+=sin(wind+root.x*.53+root.z*.3)*p.width_sway_range_kind.y*v.y*v.y;
    return pos;
}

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
    o.uv=v.xy;
    o.color=float4(p.albedo.rgb*light.rgb,float(bin>>1));
    float coverage=float((entry>>WORLD_COVERAGE_SHIFT)&255u)/255.;
    o.fade=float3(p.group.w<0.?-coverage:coverage,float((entry>>WORLD_DETAIL_SHIFT)&255u)/255.+float(bin&1u)*2.,tuning.w);
    return o;
}
