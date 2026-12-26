#include "surface.hlsli"

Brush main(float3 position : TEXCOORD0, float3 normal : TEXCOORD1,
           float4 tangent : TEXCOORD2, float2 uv : TEXCOORD3) {
    float4 p = float4(position, 1.0);
    precise float3 world = float3(dot(paint.row0, p), dot(paint.row1, p), dot(paint.row2, p));
    float3 n = unitVector(paint.n0.xyz * normal.x + paint.n1.xyz * normal.y + paint.n2.xyz * normal.z);
    precise float4 clip = view.c0 * world.x + view.c1 * world.y + view.c2 * world.z + view.c3;

    // Imperfect contours: two scales of static tremor and a small outward
    // expansion near wet silhouettes. Keep the displacement in display pixels.
    float4 mask = controls.SampleLevel(repeatUV, uv, 0);
    float3 toEye = unitVector(view.eye.xyz - world);
    float rim = 1.0 - saturate(abs(dot(n, toEye)));
    float2 screenNormal = view.c0.xy * n.x + view.c1.xy * n.y + view.c2.xy * n.z;
    screenNormal *= rsqrt(max(dot(screenNormal, screenNormal), 1e-5));
    float2 seed = position.xy * 6.1 + position.zz * float2(4.7, -8.9);
    float2 shake = float2(grain(seed), grain(turn(seed) + 5.3));
    float tooth = grain(uv * 24.0 + tangent.xy * tangent.w);
    float2 offset = 1.4 * shake + screenNormal * (0.5 * tooth + wetness(mask.b) * rim);
    clip.xy += offset * view.eye.w * (mask.r * (255.0 / 128.0)) * view.pixel.xy * (2.0 * clip.w);
#ifndef __spirv__
    clip.y = -clip.y;
#endif
    Brush result = {clip, world, n, uv};
    return result;
}
