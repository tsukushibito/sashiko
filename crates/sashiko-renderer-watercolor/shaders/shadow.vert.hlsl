struct Shadow { float4 a, b, c, d; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Shadow> shadow : register(b7);

#ifdef BATCHED
cbuffer Instances : register(b9) { float4 records[768]; }
float4 main(float3 position : TEXCOORD0, uint index : SV_InstanceID) : SV_Position {
    uint i = 12 * min(63u, uint(shadow.a.x) + index) + 8;
#ifdef NEAR_MAP
    float3 crop = shadow.a.yzw;
#endif
    Shadow instance = {records[i], records[i+1], records[i+2], records[i+3]};
#define shadow instance
#else
float4 main(float3 position : TEXCOORD0) : SV_Position {
#endif
    precise float4 clip = shadow.a * position.x + shadow.b * position.y
                        + shadow.c * position.z + shadow.d;
#ifdef NEAR_MAP
    clip.xy = clip.xy * crop.x + crop.yz;
#endif
#ifndef __spirv__
    clip.y = -clip.y;
#endif
    return clip;
}
