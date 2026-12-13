#include "raster_abi.hlsli"
struct Input {
    BISTRO_LOCATION(0) float4 previous:TEXCOORD0;
    BISTRO_LOCATION(1) float4 current:TEXCOORD1;
    BISTRO_LOCATION(2) nointerpolation float3 extent:TEXCOORD2;
};
float4 main(Input i):SV_Target0{
    float4 p=i.previous, c=i.current;
    float2 delta=(p.xy/max(p.w,1.e-6)-c.xy/max(c.w,1.e-6))*i.extent.xy*0.5;
    bool valid=i.extent.z>0. && p.w>0. && p.z>=0. && p.z<=p.w && all(abs(delta)<65504.);
    return float4(valid?delta:float2(0.,0.),valid?min(p.w,65504.):0.,min(c.w,65504.));
}
