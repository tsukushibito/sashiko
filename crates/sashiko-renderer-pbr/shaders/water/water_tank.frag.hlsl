// Quality-only planar reference. Three rows per viewing angle measure
// extinction, the hit on a metre-marked card, and emerging radiance.
#include "interface.hlsli"
cbuffer Fixture : register(b0) {
    float4 extinction_ior;
    float4 scatter_silt;
    float4 sediment_a;
    float4 sediment_s;
};
float4 main(float4 pixel : SV_Position) : SV_Target0 {
    const float depths[] = {0.,0.005,0.05,0.29,1.5};
    const float angles[] = {0.,0.872664626,1.431169987};
    uint row=(uint)pixel.y;
    float a=angles[min(row/3u,2u)];
    float y=depths[min((uint)pixel.x,4u)];
    float3 into;
    float reflection=dielectric(float3(sin(a),-cos(a),0.),float3(0,1,0),extinction_ior.w,into);
    float path=y/max(-into.y,1e-5);
    float3 sigma=extinction(extinction_ior.xyz,scatter_silt.xyz,sediment_a.xyz,sediment_s.xyz,scatter_silt.w);
    if(row%3u==1u) return float4(into,path*into.x);
    float3 trans=beer(sigma,path);
    if(row%3u==2u) {
        float gain=leaving_transmission(extinction_ior.w,reflection);
        return float4(trans*gain,gain);
    }
    return float4(trans,reflection);
}
