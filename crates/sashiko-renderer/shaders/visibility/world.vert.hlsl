#include "world.hlsli"
StructuredBuffer<Plant> instances : register(t1);
StructuredBuffer<uint> ids : register(t2);
WorldPixel main(float3 v : TEXCOORD0, uint instance : SV_InstanceID) {
    uint bin=asuint(v.z)&(WORLD_BINS-1u);
    uint entry=ids[WORLD_HEADER_WORDS+WORLD_CAPACITY*bin+(instance&(WORLD_CAPACITY-1u))];
    Plant p=instances[entry&(WORLD_CAPACITY-1u)];
    float3 root=p.base_height.xyz;
    float2 side=float2(eye_time.z-root.z,root.x-eye_time.x);
    side=dot(side,side)>.00001?normalize(side):float2(1,0);
    uint layer=(asuint(v.z)>>2)&3u;
    // Two oblique cards. A plane perpendicular to a camera-facing card
    // would be edge-on at its pivot and contribute no visible silhouette.
    if ((bin&1u)==0)
        side=.819152*side+(layer==1?.573576:-.573576)*float2(-side.y,side.x);
    float width=p.width_sway_range_kind.x;
    float3 pos=root+float3(side.x*width*v.x,p.base_height.w*v.y,side.y*width*v.x);
    pos.x+=sin(tuning.z+root.x*.53+root.z*.3)*p.width_sway_range_kind.y*v.y*v.y;
    float4 clip=project(pos);
#ifndef __spirv__
    clip.y=-clip.y;
#endif
    WorldPixel o;
    o.position=clip;
    o.uv=v.xy;
    o.color=float4(p.albedo.rgb*light.rgb,float(bin>>1));
    float coverage=float((entry>>WORLD_COVERAGE_SHIFT)&255u)/255.;
    o.fade=float2(p.group.w<0.?-coverage:coverage,float((entry>>WORLD_DETAIL_SHIFT)&255u)/255.+float(bin&1u)*2.);
    return o;
}
