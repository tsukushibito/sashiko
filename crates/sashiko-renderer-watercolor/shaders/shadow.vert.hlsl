struct Shadow { float4 a, b, c, d; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Shadow> shadow : register(b7);

float4 main(float3 position : TEXCOORD0) : SV_Position {
    precise float4 clip = shadow.a * position.x + shadow.b * position.y
                        + shadow.c * position.z + shadow.d;
#ifndef __spirv__
    clip.y = -clip.y;
#endif
    return clip;
}
