// Reuse the atmospheric radiance that lights the water. The indirect
// surface BRDF samples a full lat-long chain in units of sky illuminance.
#include "froxel_grid.hlsli"
Texture2D<float4> hemisphere : register(t1);
SamplerState sky_wrap : register(s2);
struct Level { uint mip; };
#ifdef __spirv__
[[vk::push_constant]] ConstantBuffer<Level> band;
#else
ConstantBuffer<Level> band : register(b7, space0);
#endif

float3 radiance(float3 d,float3 soil) {
    float u=dot(d.xz,d.xz)>1e-12 ? atan2(d.x,-d.z)*0.15915494 : 0.;
    float2 uv=float2(0.5+u,asin(saturate(d.y))*0.63661977);
    return lerp(soil,hemisphere.SampleLevel(sky_wrap,uv,0).rgb,smoothstep(-0.05,0.085,d.y));
}
float4 main(float4 pixel : SV_Position) : SV_Target0 {
    uint mip=min(4u,band.mip);
    float2 uv=pixel.xy/float2(256u>>mip,128u>>mip);
    float phi=(uv.x-0.5)*6.2831853;
    float theta=uv.y*3.14159265;
    float3 n=float3(cos(phi)*sin(theta),cos(theta),sin(phi)*sin(theta));
    float3 tangent=float3(-sin(phi),0.,cos(phi));
    float3 bitangent=cross(n,tangent);
    float3 ground=diffuse.rgb*float3(0.126,0.104,0.079);
    float rough=float(mip)*0.25;
    float a2=rough*rough*rough*rough;
    float3 sum=0.;
    float weight=0.;
    uint count=1u+mip*6u;
    // Approximate the GGX convolution at V=N, omitting below-horizon samples.
    [loop] for(uint i=0;i<count;++i){
        float u=(i+0.5)/float(count);
        float c=2.*(1.-u)/(1.+(a2-1.)*u)-1.;
        if(c<=0.)break;
        float az=float(i)*2.39996323;
        float3 d=c*n+sqrt(saturate(1.-c*c))*(cos(az)*tangent+sin(az)*bitangent);
        sum+=radiance(d,ground)*c;
        weight+=c;
    }
    float lux=max(3.14159265*dot(diffuse.rgb,float3(0.2126,0.7152,0.0722)),1e-6);
    return float4(min(sum/(weight*lux),65504.),1.);
}
