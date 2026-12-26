// Logical bounds include the SDF guard band. Scissoring never changes the UV
// mapping. All colours arriving through the constants are premultiplied linear.
struct Tile {
    float4 box;       // top left, dimensions in target pixels
    float4 uv;        // atlas min, max (or the two ends of a line)
    float4 color;
    float4 style;     // kind, corner radius, stroke width, SDF range in screen px
};
#ifdef __spirv__
[[vk::push_constant]] Tile tile;
#else
ConstantBuffer<Tile> tile : register(b0);
#endif
Texture2D<float4> tex : register(t0);
SamplerState linear_clamp : register(s1);

float distance_coverage(float2 uv) {
    float d = (tex.SampleLevel(linear_clamp, uv, 0).r - 0.5) * tile.style.w;
    return saturate(0.5 + 2.0 * d);
}

float4 main(float4 pixel : SV_Position) : SV_Target0 {
    float2 local = pixel.xy - tile.box.xy;
    float2 step_uv = (tile.uv.zw - tile.uv.xy) / tile.box.zw;
    float2 uv = tile.uv.xy + local * step_uv;
    if (tile.style.x == 1.0) {
        // Integrate the signed distance over a pixel. Thin Japanese strokes
        // can occupy a pixel without crossing its center at small sizes.
        float2 a = step_uv * float2(0.375, 0.125);
        float2 b = step_uv * float2(-0.125, 0.375);
        float coverage = (distance_coverage(uv + a) + distance_coverage(uv - a)
                        + distance_coverage(uv + b) + distance_coverage(uv - b)) * 0.25;
        return tile.color * coverage;
    }
    if (tile.style.x == 4.0) {
        float2 v = tile.uv.zw - tile.uv.xy;
        float2 p = pixel.xy - tile.uv.xy;
        float s = saturate(dot(p, v) / max(dot(v, v), 1e-6));
        return tile.color * saturate(0.5 + 0.5 * tile.style.z - length(p - s * v));
    }
    float radius = min(tile.style.y, min(tile.box.z, tile.box.w) * 0.5);
    float2 d = abs(local - 0.5 * tile.box.zw) - 0.5 * tile.box.zw + radius;
    float sd = length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - radius;
    float coverage = saturate(0.5 - sd);
    if (tile.style.z > 0.0) coverage -= saturate(0.5 - sd - tile.style.z);
    if (tile.style.x == 0.0) return tile.color * coverage;
    float4 image = tex.SampleLevel(linear_clamp, uv, 0);
    if (tile.style.x == 2.0) {
        float3 c = image.rgb;
        float3 linear_rgb = lerp(c / 12.92, pow((c + 0.055) / 1.055, 2.4), step(0.04045, c));
        image.rgb = linear_rgb * image.a;
    }
    return image * coverage * tile.color;
}
