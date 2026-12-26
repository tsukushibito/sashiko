#include "vfx.hlsli"
#include "aerial.hlsli"

StructuredBuffer<Particle> particles : register(t1);
StructuredBuffer<uint> indices : register(t2);

Pixel main(float3 corner : TEXCOORD0, uint instance : SV_InstanceID) {
    Pixel o;
    uint bin=min(asuint(corner.z)&7u,5u);
    Particle p=particles[indices[64+4096*bin+(instance&4095u)]&4095u];
    float3 center=p.origin.xyz;
    float size=max(0.,p.origin.w);
    float4 clip=project(center);
    float2 scale=float2(length(float3(clip_from_world[0].x,clip_from_world[1].x,clip_from_world[2].x)),
                        length(float3(clip_from_world[0].y,clip_from_world[1].y,clip_from_world[2].y)));
    float2 uv=corner.xy*0.5+0.5;
    float2 jitter=options.xy;
    if (bin==5u && eye.w!=0.) {
        // Conservative bounds for the projector even at the near plane.
        float r=size*0.72+p.style.w;
        float z=r*length(float3(clip_from_world[0].w,clip_from_world[1].w,clip_from_world[2].w));
        float2 a=clip.xy+corner.xy*r*scale;
        float2 edge=a/max(1e-6,clip.w-sign(a*corner.xy)*z);
        clip=float4(clip.w<=z ? corner.xy:clamp(edge,-1.,1.),0.,1.);
    } else if (bin!=5u && p.axis.w>0.5) {
        float4 tail=project(p.axis.xyz);
        if (p.misc.z>0.) {
            // Reproject through the last accepted camera; exclude TAA jitter.
            float3 q=p.axis.xyz;
            float4 prev=previous_clip[0]*q.x+previous_clip[1]*q.y+previous_clip[2]*q.z+previous_clip[3];
            float blend=saturate(exposure.x*exposure.y);
            if (prev.w>0.02) tail.xy+=clamp(prev.xy/prev.w+jitter-tail.xy/tail.w,-0.2,0.2)*tail.w*blend;
            float focal=dimensions.y*scale.y*0.5;
            float px=max(0.0001,size*focal/clip.w);
            float travel=length((tail.xy/tail.w-clip.xy/clip.w)*dimensions.xy*0.5);
            float coc=clamp(2.9/clip.w-0.94,0.,14.)*dimensions.y/1080.;
            if (p.style.z<0.002) coc*=0.12;
            float support=max(2.,sqrt(px*px+1.35+coc*coc));
            // A projected disc sweeps a capsule. Filter support can exceed
            // the geometric width but must not add light.
            p.color.a*=saturate(1.42*px*px/(support*(travel+px)));
            float2 axis=unit((tail.xy/tail.w-clip.xy/clip.w)*dimensions.xy);
            clip.xy-=axis*support/dimensions.xy*clip.w;
            tail.xy+=axis*support/dimensions.xy*tail.w;
            p.style.x=saturate((support-2.)*0.65);
            p.style.y=support/(travel+support);
            size=support*clip.w/focal;
        }
        float2 dir=unit((tail.xy*clip.w-clip.xy*tail.w)*dimensions.xy);
        clip=lerp(clip,tail,uv.x);
        clip.xy+=float2(-dir.y,dir.x)*corner.y*scale*(size*0.5);
        center=lerp(center,p.axis.xyz,uv.x);
        clip.xy-=jitter*clip.w;
    } else {
        float angle=p.style.x;
        float2 v=float2(cos(angle),sin(angle));
        float stretch=1.;
        if(p.style.y>0) {
            float4 tip=project(center+p.axis.xyz);
            v=unit((tip.xy*clip.w-clip.xy*tip.w)*dimensions.xy);
            stretch+=length(p.axis.xyz)*p.style.y;
        }
        clip.xy+=(v*corner.x*stretch+float2(-v.y,v.x)*corner.y)*scale*(size*0.5);
        clip.xy-=jitter*clip.w;
    }
#ifndef __spirv__
    clip.y=-clip.y;
#endif
    o.position=clip;
    o.uv=uv;
    o.origin=p.origin;
    o.axis=p.axis;
    o.rect=p.rect;
    o.style=p.style;
    o.scroll=p.misc.x;
    o.color=p.color;
    o.color.rgb*=dimensions.w;
    if (bin!=5u && options.z>0) {
        float3 ray=center-eye.xyz;
        float d=max(length(ray),0.0001);
        Air air=daylight(clamp(dot(ray,sun_wind_x.xyz)/d,-1.,1.));
        if (p.misc.y>0) { air.molecular=0; air.mist=0; }
        o.color.rgb=aerial(air,o.color.rgb,ray.y/d,d,false);
    }
    return o;
}
