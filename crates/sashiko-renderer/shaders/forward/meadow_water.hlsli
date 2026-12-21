// The meadow grid supplies 8-bit wetness above parity and LOD coverage.
void meadow_water(inout Surface s, uint flags) {
    float wet = float((flags >> 10) & 255u) / 255.0;
    if (wet <= 0.0) return;
    s.base_color *= 1.0 - 0.19 * wet;
    s.roughness = lerp(s.roughness, 0.21, 0.78 * wet);
    s.transmission *= 1.0 + 0.09 * wet;
}
