#include "froxel_grid.hlsli"
Texture2D<float4> medium : register(t1,space0);
Texture2D<float4> source : register(t2,space0);
Texture2D<float4> sunlight : register(t3,space0);
Texture2D<float4> reduced_depth : register(t4,space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> integrated : register(u0,space1);

[numthreads(8,8,1)]
void main(uint2 xy : SV_DispatchThreadID) {
    uint2 grid, size, ms, ls, ss;
    reduced_depth.GetDimensions(grid.x,grid.y);
    if (any(xy>=grid)) return;
    // The graph guarantees eight slices per atlas row. Neither addresses
    // nor the number of writes may depend on the contents of FroxelView.
    integrated.GetDimensions(size.x,size.y);
    uint layers = 8u * (size.y / grid.y);
    medium.GetDimensions(ms.x,ms.y);
    source.GetDimensions(ls.x,ls.y);
    sunlight.GetDimensions(ss.x,ss.y);
    float3 ray = fog_ray((float2(xy)+0.5)/grid);
    float scale = length(ray);
    float3 direct = light_wind_z.rgb*fog_phase(dot(ray/max(scale,1.e-6),sun_wind_x.xyz));
    float3 radiance = 0.;
    float through = 1.;
    float start = 0.;
    [loop] for (uint z=0u; z<layers; ++z) {
        uint2 at = xy+fog_offset(z,grid);
        float4 m = medium.Load(int3(min(at,ms-1u),0));
        float3 light = source.Load(int3(min(at,ls-1u),0)).rgb;
        float sun = sunlight.Load(int3(min(at,ss-1u),0)).r;
        float end = fog_depth(z+1u);
        float len = (end-start)*scale;
        float tau = m.w*len;
        float t = exp(-tau);
        // Exact Beer-Lambert integral with a stable zero-extinction limit.
        float integral = tau < 0.001 ? len*(1.-0.5*tau) : (1.-t)/m.w;
        radiance += through*integral*(light+m.rgb*direct*sun);
        through *= t;
        integrated[at] = float4(min(radiance,65504.),through);
        start = end;
    }
}
