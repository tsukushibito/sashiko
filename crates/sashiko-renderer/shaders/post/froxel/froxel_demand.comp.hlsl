#include "grid.hlsli"
#define FROXEL_VIEW b1,space0
#include "froxel_grid.hlsli"
Texture2D<float> receiver_depth : register(t2,space0);
RWStructuredBuffer<uint> candidates : register(u3,space0);

// Trace a coarse, stable set of view rays including sky. Only the final
// clipmap is requested here. Nearer levels can be shared with surfaces.
[numthreads(8,8,1)]
void main(uint2 id : SV_DispatchThreadID) {
    if ((aerosol.w<=0. && fog_settings.y<=0.) || !any(light_wind_z.rgb>0.)) return;
    uint2 size;
    receiver_depth.GetDimensions(size.x,size.y);
    float2 uv = (float2(id)+0.5)/float2(64,40);
    uint2 pixel = min(uint2(uv*size),size-1u);
    float depth = receiver_depth.Load(int3(pixel,0));
    float z = depth >= 1. ? fog_grid.w : rcp(max(inverse_clip[2].w*depth+inverse_clip[3].w,1.e-6));
    float3 ray = fog_ray(uv);
    float limit = min(eye_distance.w,min(z,fog_grid.w)*length(ray));
    ray /= max(length(ray),1.e-6);
    // Coarsest page pitch = 128/25 m. Traverse at half a page per step.
    float2 base = float2(dot(light_x.xyz,eye.xyz),dot(light_y.xyz,eye.xyz));
    float2 step_uv = float2(dot(light_x.xyz,ray),dot(light_y.xyz,ray));
    uint previous = 16384u;
    [loop] for (uint k=0u;k<128u;++k) {
        float d = min(2.56*k,limit);
        float2 texel = virtual_page_texel(base+d*step_uv,7u,page_origin[7].xy);
        if (!all(texel>=0.) || !all(texel<16384.)) break;
        uint2 page = uint2(texel)>>7u;
        uint index = page.y*128u+page.x;
        if (index!=previous) InterlockedOr(candidates[index>>5u],1u<<(index&31u));
        previous = index;
        if (d>=limit) break;
    }
}
