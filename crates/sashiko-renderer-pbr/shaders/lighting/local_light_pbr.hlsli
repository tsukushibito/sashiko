#include "local_lights.hlsli"
#include "pbr_math.hlsli"
#include "rect_light.hlsli"
#include "rect_shadow.hlsli"

#if BISTRO_LOCAL_LIGHTS == 2
Texture2D<float4> tile_masks : register(t3, space0);

uint mask_byte(float value) {
    // A caller can bind an initialized arbitrary float image to the raw
    // program. Reject out-of-range or non-finite values before conversion.
    return (uint)(value >= 0.0 && value <= 255.0 ? value : 0.0);
}

uint read_tile_mask(uint2 texel) {
    float4 bytes = tile_masks.Load(int3(texel, 0));
    return mask_byte(bytes.x) | (mask_byte(bytes.y) << 8u) |
        (mask_byte(bytes.z) << 16u) | (mask_byte(bytes.w) << 24u);
}
#endif

float3 rect_radiance(LocalLight light, float3 position, float3 n, float3 v,
                     float3 f0, float3 diffuse_color, float roughness, uint diffuse_model, float diffuse_roughness) {
    float3 u = light.half_width_range.xyz, h = light.half_height;
    float3 d = light.position_radius.xyz-position;
    if (dot(cross(u,h),d) >= 0) return 0;
    float3 nearest = d - u*clamp(dot(d,u)/dot(u,u),-1.0,1.0)
                       - h*clamp(dot(d,h)/dot(h,h),-1.0,1.0);
    float range = light.half_width_range.w;
    float radial = dot(nearest,nearest)/(range*range);
    if (radial >= 1) return 0;
    float window = 1-radial*radial;

    RectGeometry rect = {d,u,h};
#ifdef SASHIKO_GRAPH_LIGHTING
    float3 response = graph_rect(rect,v);
#else
    float3 response = rect_surface(rect,n,v,f0,1.,diffuse_color,roughness,diffuse_model,diffuse_roughness);
#endif
    return light.color_intensity.rgb * window * window * response;
}

float3 evaluate_local_light(
    uint index, float3 position, float3 n, float3 v, float3 f0, float3 diffuse_color, float roughness, uint diffuse_model, float diffuse_roughness
) {
    LocalLight light = load_local_light(index);
    if (light.half_width_range.w > 0.0) {
        float3 direct = rect_radiance(light, position, n, v, f0, diffuse_color, roughness, diffuse_model, diffuse_roughness);
        if (light.shadow_slot > 0 && any(direct > 0)) direct *= rect_visibility(light, position);
        return direct;
    }
    float3 delta = light.position_radius.xyz - position;
    float squared_distance = dot(delta, delta);
    float radius = light.position_radius.w;
    if (!(radius > 0.0) || !(squared_distance < radius * radius)) { return 0.0; }
    float3 l = unit_or(delta, n);
#ifdef SASHIKO_GRAPH_LIGHTING
    float3 response = graph_direct(v,l);
#else
    float nl = max(dot(n, l), 0.0);
    if (!(nl > 0.0)) { return 0.0; }
    float3 h = unit_or(v + l, n);
    float nv = max(dot(n, v), 0.0);
    float nh = max(dot(n, h), 0.0);
    float vh = max(dot(v, h), 0.0);
    float3 direct_brdf = evaluate_brdf(nl, nv, nh, vh, f0, 1.0, diffuse_color, roughness, diffuse_model, diffuse_roughness);
#endif
    float radial = squared_distance / (radius * radius);
    float window = max(1.0 - radial * radial, 0.0);
    float attenuation = window * window / max(squared_distance, 0.01);
    if (light.half_width_range.w < 0.0)
        attenuation *= smoothstep(light.half_height.y, light.half_height.x, dot(-l,light.half_width_range.xyz));
    float3 energy = max(light.color_intensity.rgb, 0.0) * max(light.color_intensity.w, 0.0);
#ifdef SASHIKO_GRAPH_LIGHTING
    return response * energy * attenuation;
#else
    return direct_brdf * energy * nl * attenuation;
#endif
}

float3 local_light_radiance(
    float2 pixel_center, float3 position, float3 n, float3 v, float3 f0, float3 diffuse_color, float roughness, uint diffuse_model, float diffuse_roughness
) {
    uint light_count = local_light_count();
    float3 result = 0.0;
#if BISTRO_LOCAL_LIGHTS == 2
    uint2 extent = local_light_extent();
    uint2 pixel = uint2(clamp(pixel_center, 0.0, float2(extent - 1u)));
    uint2 tile_xy = pixel / LOCAL_LIGHT_TILE_SIZE;
    uint2 dimensions;
    tile_masks.GetDimensions(dimensions.x, dimensions.y);
    uint columns = (extent.x + LOCAL_LIGHT_TILE_SIZE - 1u) / LOCAL_LIGHT_TILE_SIZE;
    uint words = dimensions.x / columns;
    uint2 texel = uint2(tile_xy.x * words, tile_xy.y);
    if (texel.y >= dimensions.y) { return result; }

    // Visit light IDs in ascending order to preserve accumulation.
    for (uint half_index = 0u; half_index < min(words, (light_count + 31u) / 32u); ++half_index) {
        uint mask = read_tile_mask(texel + uint2(half_index, 0));
        while (mask != 0u) {
            uint index = half_index * 32u + (uint)firstbitlow(mask);
            mask &= mask - 1u;
            if (index < light_count) {
                result += evaluate_local_light(index, position, n, v, f0, diffuse_color, roughness, diffuse_model, diffuse_roughness);
            }
        }
    }
#else
    for (uint index = 0u; index < light_count; ++index) {
        result += evaluate_local_light(index, position, n, v, f0, diffuse_color, roughness, diffuse_model, diffuse_roughness);
    }
#endif
    return result;
}
