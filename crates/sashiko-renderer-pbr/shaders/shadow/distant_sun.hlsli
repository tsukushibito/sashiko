// In virtual mode the fourth cascade matrix holds two world-to-UV rows
// and a positive receiver bias in metres. Zero means no static extension.
float distant_weight(float distance_m) {
    float radius = -camera.shadow_splits.w;
    if (!(radius > 0. && camera.shadow_view_projection[3][3].w > 0.)) return 0.;
    return smoothstep(.55, .95, distance_m / radius);
}

// A texel packs the top Y along four sun rays. Filter *comparisons*, so
// an opening between two canopies never creates an intermediate blocker.
float distant_tap(int2 p, int2 end, float receiver, float bias) {
    int2 at = clamp(p, int2(0, 0), end);
    float4 heights = SASHIKO_HEIGHT_MAP.Load(int3(at >> 1, 0));
    float h = heights[(at.x & 1) + (at.y & 1) * 2];
    return 1. - smoothstep(bias, 2. * bias, h - receiver);
}

float distant_visibility(float3 world) {
    float2 uv = float2(dot(float4(world, 1.), camera.shadow_view_projection[3][0]),
                       dot(float4(world, 1.), camera.shadow_view_projection[3][1]));
    if (!all(uv >= 0.) || !all(uv <= 1.)) return 1.;
    uint2 extent;
    SASHIKO_HEIGHT_MAP.GetDimensions(extent.x, extent.y);
    int2 end = int2(extent) * 2 - 1;
    float2 xy = uv * float2(extent * 2) - .5;
    int2 p = int2(floor(xy));
    float2 t = frac(xy);
    float bias = camera.shadow_view_projection[3][3].w;
    return lerp(lerp(distant_tap(p, end, world.y, bias),
                     distant_tap(p + int2(1, 0), end, world.y, bias), t.x),
                lerp(distant_tap(p + int2(0, 1), end, world.y, bias),
                     distant_tap(p + int2(1, 1), end, world.y, bias), t.x), t.y);
}
