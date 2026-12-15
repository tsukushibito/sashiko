#ifndef SASHIKO_CHARACTER_VERTEX
#define SASHIKO_CHARACTER_VERTEX

#include "raster_abi.hlsli"

// Keep both native stage signatures in the same register order.
struct CharacterVertex {
    BISTRO_LOCATION(0) float3 world : TEXCOORD0;
    BISTRO_LOCATION(1) float3 normal : TEXCOORD1;
    BISTRO_LOCATION(2) float4 tangent : TEXCOORD2;
    BISTRO_LOCATION(3) float2 uv : TEXCOORD3;
    BISTRO_LOCATION(4) float3 local : TEXCOORD4;
    BISTRO_LOCATION(5) nointerpolation float4 eye_rotation : TEXCOORD5;
    BISTRO_LOCATION(6) nointerpolation float2 scale_pupil : TEXCOORD6;
    BISTRO_LOCATION(7) nointerpolation uint controls : TEXCOORD7;
    BISTRO_LOCATION(8) nointerpolation float3 axis : TEXCOORD8;
    float4 pixel : SV_Position;
};

#endif
