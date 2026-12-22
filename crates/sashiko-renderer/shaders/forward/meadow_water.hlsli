// The meadow grid supplies 8-bit wetness above parity and LOD coverage.
void meadow_water(inout Surface s, uint flags) {
    // Average the unresolved, two-sided foliage towards the upper
    // hemisphere. Keep the triangle normal for shadow bias and the actual
    // leaf colour, light sources and visibility for the lighting pass.
    float canopy = float((flags >> 18u) & 63u) / 60.0;
    if (canopy > 0.0 && s.leaf_cluster) {
        float3 up = float3(0., 1., 0.);
        float3 hemisphere = float3(s.normal.x, abs(s.normal.y), s.normal.z);
        float3 mean = unit_or(lerp(hemisphere, up, .66), up);
        s.normal = unit_or(lerp(s.normal, mean, canopy), up);
    }
    float wet = float((flags >> 10) & 255u) / 255.0;
    if (wet <= 0.0) return;
    s.base_color *= 1.0 - 0.19 * wet;
    s.roughness = lerp(s.roughness, 0.21, 0.78 * wet);
    s.transmission *= 1.0 + 0.09 * wet;
}
