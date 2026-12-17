#include "world.hlsli"
#ifdef WORLD_IDS
uint2 main(WorldPixel p, uint primitive : SV_PrimitiveID) : SV_Target0 {
#else
float4 main(WorldPixel p) : SV_Target0 {
#endif
    float2 xy=floor(p.position.xy);
    float noise=frac(52.982*frac(dot(xy,float2(.06711,.00584))));
    // Rotate the ranks only with temporal reconstruction. Both the color
    // and the depth-equal velocity draw use exactly the same coverage.
    float d=frac(noise+p.fade.z);
    float f=p.fade.y;
    // Take the opposite side of the same screen-space pattern for a
    // group surrogate. Inner card LOD uses a separate noise rank.
    float rank=frac(noise*7.31+.17+3.*p.fade.z);
    bool removed=p.fade.x<0.?rank<1.+p.fade.x:rank>=p.fade.x;
    if (removed || (f<2.?d>=f:d<f-2.)) discard;
    float h=p.uv.y;
    float x=p.uv.x;
    // Cut out a tuft or a tapered evergreen silhouette from each card.
    float shape=p.color.w==0.?abs(frac((x+1.)*3.+sin(h*2.)*.32)*2.-1.)-.83*(1.-h)
        :abs(x)-(1.-h)*(.8+.2*frac(h*4.));
    if(shape>0.) discard;
#ifdef WORLD_IDS
    return p.id | uint2(0u,primitive&3u);
#elif defined(WORLD_MOTION)
    float4 old=p.previous, now=p.current;
    float2 delta=(old.xy/max(old.w,1.e-6)-now.xy/max(now.w,1.e-6))*p.extent.xy*0.5;
    bool valid=p.extent.z>0. && old.w>0. && old.z>=0. && old.z<=old.w && all(abs(delta)<65504.);
    return float4(valid?delta:float2(0.,0.),valid?min(old.w,65504.):0.,min(now.w,65504.));
#else
    return float4(p.color.rgb*(.42+.58*h),1.);
#endif
}
