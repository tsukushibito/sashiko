#include "surface.hlsli"

#ifdef BATCHED
cbuffer Instances : register(b9) { float4 records[768]; }
#endif
Brush main(float3 position : TEXCOORD0, float3 normal : TEXCOORD1,
           float4 tangent : TEXCOORD2, float2 uv : TEXCOORD3
#ifdef BATCHED
           , uint index : SV_InstanceID
#endif
           ) {
#ifdef BATCHED
    uint i = 12 * min(63u, uint(paint.row0.x) + index);
    Paint instance = {records[i], records[i+1], records[i+2], records[i+3],
                      records[i+4], records[i+5], records[i+6], records[i+7]};
#define paint instance
#endif
    float4 p = float4(position, 1.0);
    precise float3 world = float3(dot(paint.row0, p), dot(paint.row1, p), dot(paint.row2, p));
    float3 n = unitVector(paint.n0.xyz * normal.x + paint.n1.xyz * normal.y + paint.n2.xyz * normal.z);
    precise float4 clip = view.c0 * world.x + view.c1 * world.y + view.c2 * world.z + view.c3;

    // Interpolate displacement in display pixels. UV seams and sharp creases
    // can split normals/tangents at the same position, so never move clip.xy.
    float4 mask = controls.SampleLevel(repeatUV, uv, 0);
    float rim = 1.0 - saturate(abs(dot(n, unitVector(toEye(world)))));
    float2 screenNormal = view.c0.xy * n.x + view.c1.xy * n.y + view.c2.xy * n.z;
    screenNormal *= rsqrt(max(dot(screenNormal, screenNormal), 1e-5));
    float2 seed = position.xy * 6.1 + position.zz * float2(4.7, -8.9);
    float2 shake = float2(grain(seed), grain(turn(seed) + 5.3));
    float tooth = grain(uv * 24.0 + tangent.xy * tangent.w);
    float2 offset = 1.4 * shake + screenNormal * (0.5 * tooth + wetness(mask.b) * rim);
#ifndef __spirv__
    clip.y = -clip.y;
#endif
    Brush result = {clip, world, n, uv, offset
#ifdef BATCHED
        , paint.pigment
#ifdef CAMERA_DITHER
        , paint.controls.x
#endif
#endif
    };
    return result;
}
