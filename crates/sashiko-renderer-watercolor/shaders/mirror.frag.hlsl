// The reflected view sees the original world, light and shadow map.
// Its own eye position makes the two-sided normal choice.
#define main originalWash
#include "points.frag.hlsl"
#undef main
#include "plane.hlsli"

float4 main(Brush input) : SV_Target0 {
    float height = input.position.y - plane.center.y;
    // At contact, feather the cut over at most half a pixel using the
    // same contour weights as the main wash. Never admit submerged ink.
    float width = fwidth(height) * min(0.5, length(input.tremor) * view.eye.w);
    if (height < 0) discard;
    float coverage = width > 0 ? saturate(height / max(width, 1e-18)) : 1;
    return float4(originalWash(input).color.rgb, 1.0) * coverage;
}
