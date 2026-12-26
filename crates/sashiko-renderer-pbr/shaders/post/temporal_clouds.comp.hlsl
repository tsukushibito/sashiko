// Integrate at the center of each 2x2 footprint. Its upper-left depth
// is also the joint filter's guide. Clamp odd edges to the final pixel.
#include "temporal_view.hlsli"
#include "aerial.hlsli"
#include "clouds.hlsli"

#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> cloud_map : register(u0, space1);

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint w,h,dw,dh,levels;
    cloud_map.GetDimensions(w,h);
    if (id.x>=w || id.y>=h) return;
    depth_map.GetDimensions(0,dw,dh,levels);
    uint2 p = min(2*id.xy,uint2(dw,dh)-1);
    float d = depth_map.Load(int3(p,0));
    float2 center = min(float2(p)+1.,float2(dw,dh)-0.5);
    float2 clip = center*2./float2(dw,dh)-1.;
    float4 pos = inverse_clip[0]*clip.x+inverse_clip[1]*clip.y+inverse_clip[2]*d+inverse_clip[3];
    float3 ray = pos.xyz-eye.xyz*pos.w;
    float len = max(length(ray),1.e-6);
    float3 dir = ray/len;
    float mu = clamp(dot(dir,sun_wind_x.xyz),-1.,1.);
    float limit = d>=1. ? 65504. : len/max(pos.w,0.0000153);
    float through;
    float3 lit = clouds(float3(0,0,0),daylight(mu),dir,limit,mu,float2(p),through);
    cloud_map[id.xy] = float4(min(lit,65504.),1.-through);
}
