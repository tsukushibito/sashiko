#ifndef SASHIKO_GROUND_GRAIN
#define SASHIKO_GROUND_GRAIN

// One metre is 1.25 periods in the UV1 chart. Every tile is 2048 square,
// with 64 wrapped texels per side. The sixth tile stores the active palette.
struct GroundGrain {
    float4 color;   // linear RGB, dry roughness
    float4 relief;  // tangent XY, displacement, AO
    float4 response;
    float4 surface;
    float unshifted; // height before rotating or applying parallax
};
GroundGrain ground_grain(uint k, UvGradient chart, float phase, float2 parallax, bool shift,
    Texture2D<float4> colors, SamplerState cs, Texture2D<float4> relief, SamplerState rs) {
    float4 a=relief.Load(int3(4096+k,2048,0));
    float4 surface=relief.Load(int3(4096+k,2049,0));
    float width=max(.0625,dot(round(a.xy*255.),float2(1.,256.))/4096.);
    float2 cell=float2(k%3,k/3);
    float2 grid=float2(3.,2.);
    float2 uv=chart.uv*.8/width;
    uv+=float2(.19,-.13)*(phase-.5);
    float2 scale=(.9375*.8/width)/grid;
    float2 dx=chart.dx*scale,dy=chart.dy*scale;
    float2 at=(cell+.03125+.9375*frac(uv))/grid;
    float4 h=relief.SampleGrad(rs,at,dx,dy);
    float unshifted=h.b;
    [branch] if(shift){
        at=(cell+.03125+.9375*frac(uv+parallax*(h.b-.5)/width))/grid;
        h=relief.SampleGrad(rs,at,dx,dy);
    }
    float4 c=colors.SampleGrad(cs,at,dx,dy);
    // Crossfade a rotated patch with height-dependent edges. Transform
    // its tangent normal back into the original frame too.
    float alternate=smoothstep(.27,.69,phase);
    [branch] if(alternate>0.){
        float2 off=uv+parallax*(h.b-.5)/width;
        float2 other=(cell+.03125+.9375*frac(float2(-off.y,off.x)+float2(.17,.41)))/grid;
        float2 sx=float2(-chart.dx.y,chart.dx.x)*scale;
        float2 sy=float2(-chart.dy.y,chart.dy.x)*scale;
        float4 b=relief.SampleGrad(rs,other,sx,sy);
        b.rg=float2(b.g,1.-b.r);
        alternate=smoothstep(0.,1.,alternate+min(alternate,1.-alternate)*2.4*(b.b-h.b));
        h=lerp(h,b,alternate);
        c=lerp(c,colors.SampleGrad(cs,other,sx,sy),alternate);
    }
    GroundGrain result={c,h,a,surface,unshifted};
    return result;
}

float ground_fraction(float fraction, float sum) {
    return saturate(fraction+min(fraction,1.-saturate(fraction))*clamp(log2(max(sum/max(fraction,1.e-5),.01)),-1.,1.));
}
#endif
