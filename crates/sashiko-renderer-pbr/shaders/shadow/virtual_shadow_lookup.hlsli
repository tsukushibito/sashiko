// Resolve the biased centre once at the finest resident level. Filter taps
// address this tile's rasterized guard band, including at a clipmap corner.
bool virtual_address(float2 light_uv, uint level, out float2 atlas_texel) {
    atlas_texel = 0;
    float2 texel = virtual_page_texel(light_uv, level, virtual_origin(level));
    if (!all(texel >= 0.0) || !all(texel < 16384.0)) return false;
    uint2 page = uint2(texel) >> 7;
    uint entry = virtual_page_entry(level, page);
    if (entry == 0 || entry > VSM_CAPACITY) return false;
    atlas_texel = float2(virtual_tile_origin(entry - 1) + VSM_GUTTER)
                + (texel - float2(page * 128));
    return true;
}

float virtual_visibility(float3 world, float3 normal, float4 eye_distance, float4 axis_x,
                         float3 axis_y, float4 depth_plane, float4 shadow_bias) {
    float distance = length(world - eye_distance.xyz);
#ifdef SASHIKO_HEIGHT_MAP
    float weight = distant_weight(distance);
    float far_visibility = 1.;
    if (weight > 0.) far_visibility = distant_visibility(world);
#ifdef SASHIKO_QUALITY
    quality_sun.x = far_visibility;
#endif
    if (weight >= 1.) return far_visibility;
#else
    const float weight = 0.;
    const float far_visibility = 1.;
#endif
    if (!(distance <= eye_distance.w)) return 1.0;
    float2 uv = float2(dot(axis_x.xyz, world), dot(axis_y, world));
    float2 normal_uv = float2(dot(axis_x.xyz, normal), dot(axis_y, normal));
    float incidence = dot(normal, cross(axis_x.xyz, axis_y));
    float slope = 1.0 - saturate(incidence);
    // Depth increases away from the light. Project the receiver plane into
    // light space, limiting its slope near an edge-on projection.
    float denominator = (incidence < 0.0 ? -1.0 : 1.0) * max(abs(incidence), 0.05);
    float2 plane_slope = normal_uv * (shadow_bias.w / denominator);
    float normal_depth = dot(depth_plane.xyz, normal);
    float depth = dot(float4(world, 1.0), depth_plane);
    if (!(depth >= 0.0 && depth <= 1.0)) return 1.0;

#ifdef SASHIKO_QUALITY
    // A valid receiver with no resident ancestor is distinct from sky.
    quality_sun = float4(1., 0., 0., 2.);
#endif
    for (uint level = virtual_receiver_level(distance * axis_x.w); level < 8; ++level) {
        float pitch = float(1u << level) / 3200.0;
        float offset = pitch * shadow_bias.z * slope;
        float2 center = uv + normal_uv * offset;
        float2 center_address;
        if (!virtual_address(center, level, center_address)) continue;
        float bias = pitch * shadow_bias.w * (shadow_bias.x + slope * shadow_bias.y);
        float reference = depth + normal_depth * offset - bias;
        float2 gradient = plane_slope * pitch;
        // SampleCmp filters four comparison results with one reference depth.
        // Use the nearest depth on the receiver plane over those four centres.
        float2 phase = frac(center_address - 0.5);
        reference += dot(min(gradient, 0.0) - gradient * phase, float2(1, 1));
        float visible = 0.0;
        [unroll]
        for (int y = -1; y <= 1; ++y) {
            [unroll]
            for (int x = -1; x <= 1; ++x) {
                float2 tap = float2(x, y);
                visible += virtual_compare((center_address + tap) / 4096.0, reference + dot(gradient, tap));
            }
        }
        visible = lerp(visible / 9.0, far_visibility, weight);
#ifdef SASHIKO_QUALITY
        quality_sun = float4(visible, float(level),
            level > virtual_receiver_level(distance * axis_x.w) ? 1. : 0., 1.);
#endif
        return visible;
    }
#ifdef SASHIKO_HEIGHT_MAP
    // The coarsest virtual page can also be absent under load.
    if (camera.shadow_view_projection[3][3].w > 0.) {
        float fallback = weight > 0. ? far_visibility : distant_visibility(world);
#ifdef SASHIKO_QUALITY
        quality_sun.x = fallback;
#endif
        return fallback;
    }
#endif
    return 1.0;
}
