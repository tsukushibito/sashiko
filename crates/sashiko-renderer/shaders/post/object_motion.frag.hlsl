#include "raster_abi.hlsli"
#ifdef SASHIKO_MOTION_COVERAGE
#include "material_sampling.hlsli"
#endif
struct Input {
    BISTRO_LOCATION(0) float4 previous:TEXCOORD0;
    BISTRO_LOCATION(1) float4 current:TEXCOORD1;
#ifdef SASHIKO_MOTION_COVERAGE
    BISTRO_LOCATION(2) nointerpolation float4 extent:TEXCOORD2;
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(3) float2 uv:TEXCOORD3;
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(4) float2 uv1:TEXCOORD4;
#endif
#else
    BISTRO_LOCATION(2) nointerpolation float3 extent:TEXCOORD2;
#endif
};
#ifdef SASHIKO_MOTION_COVERAGE
float4 main(Input i, bool front:SV_IsFrontFace):SV_Target0 {
    float2 a=0., b=0.;
#ifndef SASHIKO_NO_UV0
    a=i.uv;
#endif
#ifdef SASHIKO_UV1
    b=i.uv1;
#endif
    graph_mask(a,b,front != (i.extent.w != 0.));
#else
float4 main(Input i):SV_Target0{
#endif
    float4 p=i.previous, c=i.current;
    float2 delta=(p.xy/max(p.w,1.e-6)-c.xy/max(c.w,1.e-6))*i.extent.xy*0.5;
    bool valid=i.extent.z>0. && p.w>0. && p.z>=0. && p.z<=p.w && all(abs(delta)<65504.);
    return float4(valid?delta:float2(0.,0.),valid?min(p.w,65504.):0.,min(c.w,65504.));
}
