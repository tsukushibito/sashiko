#include "froxel_grid.hlsli"
#include "raster_abi.hlsli"

cbuffer Media : register(b1,space0) {
    float4 regions[256]; // centre/feather, radius or extents/type, sigma_s/t, emission
};
ConstantBuffer<CameraData> camera : register(b4,space0);
Texture2D<float4> tile_depth : register(t10,space0);
Texture2D<float4> old_medium : register(t11,space0);
Texture2D<float4> old_light : register(t12,space0);
Texture2D<float4> old_sun : register(t13,space0);
SamplerState fog_linear : register(s14,space0);
#include "froxel_lighting.hlsli"
#include "froxel_shadow.hlsli"
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> medium_out : register(u0,space1);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> light_out : register(u1,space1);
#ifdef __spirv__
[[vk::image_format("rgba8")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> sun_out : register(u2,space1);

float4 medium_at(float3 world, out float3 emission) {
    float4 medium = 0.;
    emission = 0.;
    if (options.z > 0.) {
        float density = aerosol.w * exp(min((eye.y-world.y)/options.z,8.));
        medium = float4(aerosol.rgb,1.)*density;
    }
    [loop] for (uint i=0u; i<64u && i<fog_settings.y; ++i) {
        float4 center = regions[4u*i];
        float4 shape = regions[4u*i+1u];
        float3 relative = world-center.xyz;
        float3 q = abs(relative)-shape.xyz;
        float d = shape.w>0. ? length(relative)-shape.x : length(max(q,0.));
        float w = d<=0. ? 1. : 1.-smoothstep(0.,max(center.w,1.e-6),d);
        medium += w*regions[4u*i+2u];
        emission += w*regions[4u*i+3u].rgb;
    }
    return medium;
}

float4 previous_field(Texture2D<float4> field, float2 a, float2 b, float t) {
    return lerp(field.SampleLevel(fog_linear,a,0.),field.SampleLevel(fog_linear,b,0.),t);
}

void accumulate(float3 world, inout float4 medium, inout float3 lighting, inout float4 sun) {
    if (!(options.x>0.)) return;
    float4 p = old_clip[0]*world.x+old_clip[1]*world.y+old_clip[2]*world.z+old_clip[3];
    if (!(p.w>0. && p.w<=fog_grid.w) || !all(abs(p.xy)<=p.w)) return;
    float2 uv = p.xy/p.w*0.5+0.5;
    float z = clamp(fog_layer(p.w)-0.5,0.,fog_grid.z-1.);
    float2 a = fog_uv(uv,uint(z));
    float2 b = fog_uv(uv,min(uint(z)+1u,uint(fog_grid.z)-1u));
    float4 prior = previous_field(old_sun,a,b,frac(z));
    // Alpha encodes culled (0), active without a sun sample (0.5) and
    // active with a sample (1). New media cannot inherit a dummy lit value.
    if (prior.a<0.49) return;
    float weight = min(0.92,prior.g*16./(prior.g*16.+1.));
    float4 m = previous_field(old_medium,a,b,frac(z));
    float4 delta = abs(m-medium);
    float error = max(max(delta.x,delta.y),max(delta.z,delta.w));
    float stable = saturate(1.-error/(0.0001+0.4*max(m.w,medium.w)));
    medium = lerp(medium,m,weight*stable);
    float3 l = previous_field(old_light,a,b,frac(z)).rgb*options.x;
    float3 diff = abs(l-lighting)/max(max(l,lighting),0.00001);
    float reactive = saturate(max(diff.x,max(diff.y,diff.z))*2.);
    lighting = lerp(lighting,l,weight*stable*(1.-reactive));
    // Keep radiance history across changes in VSM residency, but reject
    // visibility when the page appeared/disappeared or was never sampled.
    if (sun.a<0.99) {
        sun.g = min(1.,prior.g+1./16.);
    } else if (prior.a>=0.99 && abs(prior.b-sun.b)<0.1) {
        sun.r = lerp(sun.r,prior.r,weight*fog_frame.z);
        sun.g = min(1.,prior.g*fog_frame.z+1./16.);
    }
}

float3 jitter(uint2 pixel) {
    if (fog_settings.w<0.5) return 0.5;
    uint h = pixel.x*1664525u+pixel.y*1013904223u;
    h = (h^(h>>16))*0x7feb352du;
    h = (h^(h>>15))*0x846ca68bu;
    float3 seed = (float3(h&1023u,(h>>10)&1023u,(h>>20)&1023u)+0.5)/1024.;
    return frac(seed+eye.w*float3(1.,7.,17.));
}

[numthreads(8,8,1)]
void main(uint2 pixel : SV_DispatchThreadID) {
    uint2 size;
    medium_out.GetDimensions(size.x,size.y);
    if (any(pixel>=size)) return;
    uint2 grid = max(uint2(fog_grid.xy),1u);
    uint2 tile = pixel/grid;
    uint layer = tile.y*8u+tile.x;
    uint2 xy = pixel%grid;
    uint2 bounds;
    tile_depth.GetDimensions(bounds.x,bounds.y);
    float near_z = fog_depth(layer);
    if (near_z > tile_depth.Load(int3(min(xy,bounds-1u),0)).r) {
        medium_out[pixel] = 0.;
        light_out[pixel] = 0.;
        sun_out[pixel] = 0.;
        return;
    }
    float3 offset = jitter(pixel);
    float2 uv = (float2(xy)+offset.xy)/grid;
    float z = lerp(near_z,fog_depth(layer+1u),offset.z);
    float3 ray = fog_ray(uv);
    float3 world = eye.xyz+ray*z;
    float3 emission;
    float4 medium = medium_at(world,emission);
    float3 source = emission*fog_fill.w;
    float4 sun = float4(1.,1./16.,0.,0.5);
    if (any(medium.rgb>0.)) {
        source += medium.rgb * (fog_indirect(world)+fog_local(uv,world,normalize(ray)));
        if (any(light_wind_z.rgb>0.)) {
            float missing;
            sun.r = fog_visibility(world,z,missing);
            sun.b = missing;
            sun.a = 1.;
        }
    }
    // Reproject the cell centre, not its stochastic integration sample.
    float3 centre = eye.xyz + fog_ray((float2(xy)+0.5)/grid)*fog_depth(layer+0.5);
    accumulate(centre,medium,source,sun);
    medium_out[pixel] = min(medium,65504.);
    light_out[pixel] = float4(clamp(source,0.,65504.),0.);
    sun_out[pixel] = sun;
}
