#include "world.hlsli"
float4 main(WorldPixel p) : SV_Target0 {
    float2 xy=floor(p.position.xy);
    float d=frac(52.982*frac(dot(xy,float2(.06711,.00584))));
    float f=p.fade.y;
    // Take the opposite side of the same screen-space pattern for a
    // group surrogate. Inner card LOD uses a separate noise rank.
    float rank=frac(d*7.31+.17);
    bool removed=p.fade.x<0.?rank<1.+p.fade.x:rank>=p.fade.x;
    if (removed || (f<2.?d>=f:d<f-2.)) discard;
    float h=p.uv.y;
    float x=p.uv.x;
    // Cut out a tuft or a tapered evergreen silhouette from each card.
    float shape=p.color.w==0.?abs(frac((x+1.)*3.+sin(h*2.)*.32)*2.-1.)-.83*(1.-h)
        :abs(x)-(1.-h)*(.8+.2*frac(h*4.));
    if(shape>0.) discard;
    return float4(p.color.rgb*(.42+.58*h),1.);
}
