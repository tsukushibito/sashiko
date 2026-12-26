#define CELESTIAL_VIEW
#include "froxel_transfer.hlsli"
Texture2D<float4> firmament : register(t5, space0);
#include "celestial.hlsli"
Texture2D<float> depth_map : register(t1, space0);
Texture2D<float4> scene : register(t2, space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> atmosphere : register(u0, space1);

float3 fog_composite_at(Air air, float3 color, float3 dir, float d, bool sky, float2 pixel) {
    uint2 size;
    atmosphere.GetDimensions(size.x,size.y);
    float2 uv = (pixel+0.5)/size;
    float z = d/max(length(fog_ray(uv)),1.e-6);
    return fog_transfer(air,color,uv,z,dir.y,d,sky,false);
}
#define FROXEL_COMPOSITE
#include "clouds.hlsli"

[numthreads(8,8,1)]
void main(uint2 p : SV_DispatchThreadID) {
    uint2 size, ds, ss;
    atmosphere.GetDimensions(size.x,size.y);
    if (any(p>=size)) return;
    scene.GetDimensions(ss.x,ss.y);
    depth_map.GetDimensions(ds.x,ds.y);
    float4 color = scene.Load(int3(min(p,ss-1u),0));
    float depth = depth_map.Load(int3(min(p,ds-1u),0));
    bool sky = depth>=1.;
    float2 uv = (float2(p)+0.5)/size;
    float3 ray = fog_ray(uv);
    float len = max(length(ray),1.e-6);
    float3 dir = ray/len;
    float mu = clamp(dot(dir,sun_wind_x.xyz),-1.,1.);
    Air air = daylight(mu);
    float z = sky ? 65504. : rcp(max(inverse_clip[2].w*depth+inverse_clip[3].w,0.0000153));
    float distance_m = z*len;
    if (sky && options.z>0.) {
        color.rgb = celestial_background(dir,mu,uv,float2(size));
        color.a = 1.; // The procedural sky supplies the complete backdrop.
    }
    color.rgb = fog_transfer(air,color.rgb,uv,z,dir.y,distance_m,sky,false);
    float cloud_transmission;
    color.rgb = clouds(color.rgb,air,dir,min(distance_m,65504.),mu,float2(p),cloud_transmission);
    // Physical film adds its environment through uncovered alpha only.
    if (sky && color.a<1.)
        color.a = 1.-(1.-color.a)*fog_sample(uv,z).a*cloud_transmission;
    atmosphere[p] = float4(min(color.rgb,65504.),color.a);
}
