#include "world_layout.hlsli"
#include "environment.hlsli"
// Four 16-byte lanes per placement. History is a separate per-view array.
struct Plant {
    float4 base_height;
    float4 width_sway_range_kind;
    float4 albedo;
    float4 group; // xyz pivot, signed transition radius (+ member, - surrogate)
};
cbuffer WorldCamera : register(b0) {
    float4 columns[4];
    float4 eye_time;
    float4 screen; // width, height, focal length in pixels, detail threshold
    float4 light;
    float4 tuning; // density, exact integer block reset mask, reserved, coverage rotation
    WindField current_wind;
    WindField previous_wind;
};
float4 project(float3 p) {
    return columns[0]*p.x+columns[1]*p.y+columns[2]*p.z+columns[3];
}
struct WorldPixel {
    float4 position : SV_Position;
    nointerpolation float4 color : TEXCOORD0;
    float2 uv : TEXCOORD1;
    nointerpolation float3 fade : TEXCOORD2;
#ifdef WORLD_IDS
    nointerpolation uint2 id : TEXCOORD3;
#endif
#ifdef WORLD_MOTION
    float4 previous : TEXCOORD3;
    float4 current : TEXCOORD4;
    nointerpolation float3 extent : TEXCOORD5;
#endif
};
