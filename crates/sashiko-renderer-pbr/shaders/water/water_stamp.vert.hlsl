#include "raster_vertex.hlsli"
#include "water_view.hlsli"

StructuredBuffer<float4> impacts : register(t1);
struct Wave {
    float4 position : SV_Position;
    BISTRO_LOCATION(0) float4 radial : TEXCOORD0;
};

Wave main(float2 corner : TEXCOORD0, uint instance : SV_InstanceID) {
    float4 impact=impacts[min(instance,1279u)];
    bool foot=impact.w<0.;
    float t=impact.z;
    float radius=foot ? 0.074+0.85*t : 0.012+(0.17+0.11*saturate(abs(impact.w)*0.55))*t;
    float2 local=corner*(radius+(foot ? 0.115:0.055));
    float2 uv=(impact.xy-shore.zw+local)*(2.*patch_time.z);
#ifndef __spirv__
    uv.y=-uv.y;
#endif
    Wave o;
    o.position=float4(uv,0.5,1.);
    o.radial=float4(local,t,impact.w);
    return o;
}
