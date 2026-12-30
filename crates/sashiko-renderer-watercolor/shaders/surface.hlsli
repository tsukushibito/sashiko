#include "view.hlsli"
#include "noise.hlsli"

struct Paint {
    float4 row0, row1, row2; // object to world
    float4 n0, n1, n2;       // inverse transpose columns, local effect gains
    float4 pigment;          // reflectance, density
    float4 controls;         // dilution, cangiante, wetness, dilution area
};
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Paint> paint : register(b7);

Texture2D<float4> controls : register(t1);
SamplerState repeatUV : register(s2);

struct Brush {
    float4 clip : SV_Position;
    float3 position : TEXCOORD0;
    float3 normal : TEXCOORD1;
    float2 uv : TEXCOORD2;
    float2 tremor : TEXCOORD3;
#ifdef BATCHED
    nointerpolation float4 ink : TEXCOORD4;
#ifdef CAMERA_DITHER
    nointerpolation float coverage : TEXCOORD5;
#endif
#endif
};

float3 unitVector(float3 v) {
    return v * rsqrt(max(dot(v, v), 1e-18));
}

// Interpolate from the material at 128 to either endpoint of the control.
float wetness(float blue) {
    float delta = blue * 255.0 - 128.0;
    return saturate(paint.controls.z + delta * (delta < 0.0
        ? paint.controls.z / 128.0 : (1.0 - paint.controls.z) / 127.0));
}
