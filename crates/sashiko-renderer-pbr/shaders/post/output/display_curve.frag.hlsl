Texture2D<float4> scene : register(t0,space0);
Texture2D<float4> adapted : register(t1,space0);
#ifdef AGX
Texture2D<float4> formation : register(t2,space0);
float3 lut(int3 p) {
    return formation.Load(int3(p.x + 57*p.y, p.z, 0)).xyz;
}
float3 curve(float3 rgb) {
    const float3x3 to_e = float3x3(
        0.55946305,0.30477581,0.13581294,
        0.07623326,0.78795240,0.13577485,
        0.06553751,0.16454273,0.76974153);
    float3 coord = saturate((log2(max(mul(to_e,rgb),1e-10))+12.47393)/25.)*56.;
    int3 p = min(int3(coord),55);
    float3 f = coord-p;
    // Sort fractional coordinates to select the OCIO tetrahedron.
    int3 hi = f.x>=f.y && f.x>=f.z ? int3(1,0,0) : (f.y>=f.z ? int3(0,1,0) : int3(0,0,1));
    int3 lo = f.z<=f.y && f.z<=f.x ? int3(0,0,1) : (f.y<=f.x ? int3(0,1,0) : int3(1,0,0));
    float large = max(f.x,max(f.y,f.z)), small = min(f.x,min(f.y,f.z));
    float middle = f.x+f.y+f.z-large-small;
    float3 formed = (1-large)*lut(p)+(large-middle)*lut(p+hi)
                  +(middle-small)*lut(p+1-lo)+small*lut(p+1);
    return pow(max(formed,0.),2.4);
}
#else
#include "pbr_neutral.hlsli"
#define curve pbr_neutral
#endif
struct Display { float scale; uint automatic; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Display> params : register(b7,space0);
float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 ev = params.automatic ? adapted.Load(int3(0,0,0)).xy : float2(0.,0.);
    float gain = params.scale * exp2(ev.x + ev.y);
    return float4(saturate(curve(max(0.,scene.Load(int3(int2(position.xy),0)).rgb*gain))),1.);
}
