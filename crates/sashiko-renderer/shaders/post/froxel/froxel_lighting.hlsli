#include "local_lights.hlsli"
Texture2D<float4> tile_masks : register(t3,space0);
Texture2D<float4> irradiance_image : register(t5,space0);
#define FROXEL_INDIRECT
#include "probe_volume.hlsli"

static const float FOG_INV_PI = 0.31830988618;

// Isotropic incident radiance. Keep the spatial lighting lookup separate
// from medium evaluation and from the front-to-back integral.
float3 fog_indirect(float3 world) {
    // The baked or environment source replaces the analytic sky fill so
    // indoor probes can stay dark. Explicit artistic fill is always additive.
    float3 indirect = diffuse.rgb;
    if (camera.shadow_bias.w == 16. || camera.shadow_bias.w == 17.) {
        // A zero normal gives equal facing weights and half the upper
        // hemisphere outside the field. DDGI is already in radiance units.
        float4 unused;
        indirect = fog_fill.w*ddgi_lighting(world,0.,0.,fog_linear,0.,1.,unused);
    } else if (camera.shadow_bias.w >= 1. && camera.shadow_bias.w < 16.) {
        indirect = (fog_fill.w*FOG_INV_PI)*probe_irradiance(world,0.,0.,baked_blend());
    } else if (camera.shadow_bias.w < 1. && camera.environment.x > 0.) {
        // Six axes of the diffuse lat-long map approximate its spherical mean.
        float3 irradiance = 0.;
        [unroll] for (int k=0; k<4; ++k) {
            irradiance += irradiance_image.SampleLevel(fog_linear,float2((k+0.5)*0.25,0.5),0.).rgb;
        }
        irradiance += irradiance_image.SampleLevel(fog_linear,float2(0.5,0.),0.).rgb;
        irradiance += irradiance_image.SampleLevel(fog_linear,float2(0.5,1.),0.).rgb;
        indirect = (fog_fill.w*FOG_INV_PI/6.)*camera.environment.x*irradiance;
    }
    return fog_fill.rgb*fog_fill.w + indirect;
}

float3 fog_local_light(uint index, float3 world, float3 dir) {
    LocalLight light = load_local_light(index);
    float3 delta = light.position_radius.xyz-world;
    float d2 = dot(delta,delta);
    float r2 = light.position_radius.w*light.position_radius.w;
    if (light.half_width_range.w>0. || !(d2<r2)) return 0.;
    float3 l = delta*rsqrt(max(d2,1.e-8));
    float radial = d2/r2;
    float window = max(1.-radial*radial,0.);
    float falloff = window*window/max(d2,0.01);
    if (light.half_width_range.w<0.)
        falloff *= smoothstep(light.half_height.y,light.half_height.x,dot(-l,light.half_width_range.xyz));
    return light.color_intensity.rgb*(light.color_intensity.w*falloff*fog_phase(dot(dir,l)));
}

float3 fog_local(float2 uv, float3 world, float3 dir) {
    if (fog_frame.x <= 0.) return 0.;
    float3 lighting = 0.;
    uint count = local_light_count();
    uint2 size;
    local_lights.GetDimensions(size.x,size.y);
    if (size.x > 1u && local_lights.Load(int3(min(1u,size.x-1u),0,0)).x > 0.) {
        uint2 extent = local_light_extent();
        uint2 tile = min(uint2(saturate(uv)*extent),extent-1u)/LOCAL_LIGHT_TILE_SIZE;
        tile_masks.GetDimensions(size.x,size.y);
        if (tile.y>=size.y) return 0.;
        uint words = size.x/((extent.x+LOCAL_LIGHT_TILE_SIZE-1u)/LOCAL_LIGHT_TILE_SIZE);
        [loop] for (uint i=0; i<min(words,(count+31u)/32u); ++i) {
            uint4 b = uint4(clamp(tile_masks.Load(int3(tile.x*words+i,tile.y,0)),0.,255.));
            uint mask = b.x | b.y<<8u | b.z<<16u | b.w<<24u;
            while (mask != 0u) {
                uint index = i*32u+firstbitlow(mask);
                mask &= mask-1u;
                if (index<count) lighting += fog_local_light(index,world,dir);
            }
        }
    } else {
        [loop] for (uint i=0u; i<count; ++i) lighting += fog_local_light(i,world,dir);
    }
    return lighting*(fog_fill.w*FOG_INV_PI);
}
