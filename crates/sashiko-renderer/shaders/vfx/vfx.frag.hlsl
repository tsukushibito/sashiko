#ifdef FROXEL_BLEND
#define FROXEL_VIEW b5,space0
#define FROXEL_TEXTURE t6,space0
SamplerState fog_linear : register(s7,space0);
#define FROXEL_SAMPLER fog_linear
#include "froxel_transfer.hlsli"
// Both camera blocks retain their normal byte layouts.
#define inverse_clip vfx_inverse_clip
#define options vfx_options
#define eye vfx_eye
#define aerosol vfx_aerosol
#define sun_wind_x vfx_sun
#define light_wind_z vfx_light
#define incident vfx_incident
#define diffuse vfx_diffuse
#endif
#include "vfx.hlsli"
Texture2D<float4> atlas : register(t3);
#ifndef SCREEN
Texture2D<float> depth_map : register(t4);
float3 world(float2 ndc, float d) {
    float4 p=ndc.x*inverse_clip[0]+ndc.y*inverse_clip[1]+d*inverse_clip[2]+inverse_clip[3];
    return p.xyz/max(p.w,1e-8);
}
#endif

float4 main(Pixel i) : SV_Target0 {
    float2 uv=i.uv;
    float opacity=i.color.a;
#ifndef SCREEN
    uint w,h;
    depth_map.GetDimensions(w,h);
    float2 extent=float2(w,h);
    bool decal=i.axis.w>1.5;
    // Decals rasterize before reconstruction. Sprites are at the stable
    // display resolution and test against jittered scene depth.
    float2 sample_at=decal ? i.position.xy
        : (i.position.xy/max(dimensions.xy,1.)+0.5*options.xy)*extent;
    int2 xy=int2(clamp(sample_at,0.,extent-1.));
    float d=depth_map.Load(int3(xy,0));
    float2 ndc=sample_at/extent*2.-1.;
    float3 surface=world(ndc,d);
    if(decal) {
        float3 relative=surface-i.origin.xyz;
        float3 n=i.axis.xyz;
        float3 normal=cross(ddx(surface),ddy(surface));
        float slope=abs(dot(normal,n))*rsqrt(max(dot(normal,normal),1e-24));
        if(d>=1. || abs(dot(n,relative))>i.style.w || slope<0.35) discard;
        float3 x=normalize(cross(abs(n.y)>0.95 ? float3(0,0,1):float3(0,1,0),n));
        float3 y=cross(n,x);
        float2 v=float2(cos(i.style.x),sin(i.style.x));
        float2 q=float2(dot(relative,x),dot(relative,y))/max(i.origin.w,1e-6);
        uv=0.5+float2(dot(q,v),dot(q,float2(-v.y,v.x)));
        if(any(uv<0.) || any(uv>1.)) discard;
        opacity*=smoothstep(0.35,0.55,slope);
    } else {
        if(i.position.z>d) discard;
        if(i.style.z>0. && d<1.) opacity*=saturate(length(surface-world(ndc,i.position.z))/i.style.z);
    }
#endif
    float4 tex;
    if(i.style.w<0.) {
        float2 r=abs(uv*2.-1.);
        float cap=max(0.,1.-(1.-r.x)/max(i.style.y,1.e-6));
        float profile=lerp(saturate(1.-r.y-cap*cap)*1.32,saturate(1.-r.y*r.y-cap*cap),i.style.x);
        // Curved highlights along the falling drop, never a repeated dash.
        float oscillation=0.9+0.1*cos(uv.x*7.+dot(i.origin.xyz,float3(8.,13.,21.)));
        tex=float4(1.,1.,1.,profile*oscillation);
    } else {
        if(i.scroll!=0.) uv.x=frac(uv.x+i.scroll);
        uint aw,ah;
        atlas.GetDimensions(aw,ah);
        float2 pixels=float2(aw,ah);
        float2 lo=i.rect.xy*pixels, hi=(i.rect.xy+i.rect.zw)*pixels;
        float2 a=clamp(lerp(lo,hi,uv)-0.5,lo,max(lo,hi-1.));
        int2 base=int2(clamp(a,0.,pixels-1.));
        int2 next=min(base+1,int2(aw,ah)-1);
        float2 f=frac(a);
        tex=lerp(lerp(atlas.Load(int3(base,0)),atlas.Load(int3(next.x,base.y,0)),f.x),
                        lerp(atlas.Load(int3(base.x,next.y,0)),atlas.Load(int3(next,0)),f.x),f.y);
    }
    float alpha=saturate(opacity*tex.a);
    float3 color = clamp(tex.rgb*i.color.rgb,0.,65504.);
#ifdef FROXEL_BLEND
#ifdef FROXEL_ADDITIVE
    const bool additive=true;
#else
    const bool additive=false;
#endif
    // Reconstruct from the fragment's device depth on both native targets.
    // The rasterizer W convention differs between shader front ends.
    float z = rcp(max(inverse_clip[2].w*i.position.z+inverse_clip[3].w,1.e-8));
    color = fog_surface(color,sample_at/extent,z,additive);
#endif
    return float4(color*alpha,alpha);
}
