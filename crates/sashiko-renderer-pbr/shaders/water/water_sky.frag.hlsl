#define CELESTIAL_VIEW
#include "froxel_grid.hlsli"
#include "aerial.hlsli"
Texture2D<float4> firmament : register(t1);
#include "celestial.hlsli"
#define SKY_REFLECTION
#include "clouds.hlsli"

// Upper hemisphere with a periodic azimuth. Omit celestial discs. Their
// finite solid angle and the water BRDF are evaluated at full resolution.
float4 main(float4 p : SV_Position) : SV_Target0 {
    float2 uv=p.xy/float2(384,192);
    float a=(uv.x-0.5)*6.2831853;
    float b=uv.y*1.57079633;
    float3 d=float3(sin(a)*cos(b),sin(b),-cos(a)*cos(b));
    float mu=clamp(dot(d,sun_wind_x.xyz),-1.,1.);
    Air air=daylight(mu);
    float night=1.-smoothstep(-0.309,-0.105,bodies[0].y);
    float3 background=float3(0.000100,0.000116,0.000145)*night;
    if(bodies[3].x>0. && bodies[3].w>=0.) {
        float4 spin=bodies[2];
        float3 local=rotate_sky(d,spin.xyz,-spin.w);
        float2 q=float2(0.5+atan2(local.x,-local.z)*0.15915494,0.5-asin(clamp(local.y,-1.,1.))*0.31830989);
        float3 band=atlas_sample(q,int2(0,0),int2(1024,512),true).rgb;
        background+=band*band*(0.0025*bodies[3].x);
    }
    float3 color=aerial(air,background*bodies[1].w,d.y,65504.,true);
    float transmission;
    color=clouds(color,air,d,65504.,mu,p.xy,transmission);
    return float4(clamp(color,0.,65504.),transmission);
}
