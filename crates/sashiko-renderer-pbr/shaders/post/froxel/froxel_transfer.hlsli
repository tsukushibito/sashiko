#include "froxel_grid.hlsli"
#include "aerial.hlsli"

#ifndef FROXEL_TEXTURE
#define FROXEL_TEXTURE t3, space0
#endif
Texture2D<float4> fog_integral : register(FROXEL_TEXTURE);
#ifndef FROXEL_SAMPLER
SamplerState fog_sampler : register(s4,space0);
#define FROXEL_SAMPLER fog_sampler
#endif

// Stored samples are at the far boundary of each interval. The camera
// itself has no radiance and unit transmittance. Never filter across tiles.
float4 fog_sample(float2 uv, float z) {
    float f = fog_layer(z);
    uint i = min(uint(f),uint(fog_grid.z)-1u);
    float a = fog_depth(i);
    float b = fog_depth(i+1u);
    float t = saturate((z-a)/max(b-a,1.e-8));
    float4 near_value = float4(0,0,0,1);
    if (i>0u) near_value = fog_integral.SampleLevel(FROXEL_SAMPLER,fog_uv(uv,i-1u),0.);
    float4 far_value = fog_integral.SampleLevel(FROXEL_SAMPLER,fog_uv(uv,i),0.);
    return lerp(near_value,far_value,t);
}

float3 fog_transfer(Air air, float3 color, float2 uv, float z, float elevation,
                    float distance_m, bool sky, bool additive) {
    float4 fog = fog_sample(uv,z);
    if (additive) {
        air.molecular = 0.;
        air.mist = 0.;
        fog.rgb = 0.;
    }
    float local_m = min(distance_m, distance_m*(fog_grid.w/max(z,1.e-8)));
    float3 far_color = aerial_residual(air,color,elevation,distance_m,sky,local_m);
    return min(fog.rgb+fog.a*far_color,65504.);
}

float3 fog_surface(float3 color, float2 uv, float z, bool additive) {
    float3 ray = fog_ray(uv);
    float len = max(length(ray),1.e-6);
    float3 dir = ray/len;
    float mu = clamp(dot(dir,sun_wind_x.xyz),-1.,1.);
    return fog_transfer(daylight(mu),color,uv,z,dir.y,z*len,false,additive);
}
