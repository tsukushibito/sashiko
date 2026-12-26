#include "vfx.hlsli"

// Contiguous runs of a burst share a seed, birth time and curve parameters.
// Ordering by exclusive end allows a bounded lookup even for sparse bursts.
struct Run {
    uint4 range; // start, end, seed, initial particle number
    float4 origin; // age in seconds
    float4 spread; // fraction of lifetime
    float4 velocity; // drag
    float4 scatter; // kind
    float4 acceleration; // additive
    float4 wind; // rotation
    float4 axis; // endpoint or projection normal, size
    float4 color;
    float4 rect;
    float4 style; // stretch, softness, projector half-depth, scroll
};
StructuredBuffer<Run> runs : register(t1);
RWStructuredBuffer<Particle> particles : register(u2);
RWStructuredBuffer<uint> indices : register(u3);
float3 noise(uint seed) {
    uint3 x = seed + uint3(0x3c6ef372u,0x9e3779b9u,0xdaa66d2bu);
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return float3(x >> 8)*(2./16777216.)-1.;
}
#include "rain.hlsli"
[numthreads(64,1,1)]
void main(uint id : SV_DispatchThreadID) {
    Particle p = (Particle)0;
    uint lo=0, hi=min(asuint(dimensions.z)&255u,128u);
    if (hi!=0 && id<runs[min(hi-1,127u)].range.y) {
        [unroll] for(uint step=0;step<8;++step) {
            uint mid=(lo+hi)/2;
            if (lo<hi) {
                if (runs[min(mid,127u)].range.y<=id) lo=mid+1;
                else hi=mid;
            }
        }
        Run b=runs[min(lo,127u)];
        uint seed=b.range.z ^ ((id-b.range.x+b.range.w)*0x85ebca6bu);
        float t=b.origin.w;
        float3 speed=b.velocity.xyz+b.scatter.xyz*noise(seed^0x19ba0543u);
        float3 pos=b.origin.xyz;
        float kind=b.scatter.w;
        if (kind<0.5) {
            pos+=b.spread.xyz*noise(seed);
            // Closed form of dv/dt = acceleration - drag*(v-wind).
            float k=b.velocity.w;
            float kt=k*t;
            float decay=exp(-max(0.,kt));
            float move=kt<0.001 ? t*(1.-0.5*kt) : (1.-decay)/max(k,1e-12);
            float accel=kt<0.001 ? t*t*(0.5-kt/6.) : (t-move)/max(k,1e-12);
            pos+=speed*move+b.wind.xyz*(t-move)+b.acceleration.xyz*accel;
            speed=b.wind.xyz+(speed-b.wind.xyz)*decay+b.acceleration.xyz*move;
        }
        p.origin=float4(pos,b.axis.w);
        p.axis=float4(kind<0.5 ? speed:b.axis.xyz,kind);
        p.color=b.color;
        p.rect=b.rect;
        p.style=float4(b.wind.w,b.style.xyz);
        p.misc=float4(b.style.w,b.acceleration.w,0,0);
        bool rain=kind>=3.;
        if(rain) {
            rain_particle(b,id-b.range.x+b.range.w,seed,p);
            pos=p.origin.xyz;
            kind=1.;
        }
        float4 clip=project(pos);
        float radius=kind>1.5 ? b.axis.w*0.72+b.style.z : b.axis.w*(1.+length(speed)*b.style.x);
        float2 extent=radius*float2(length(float3(clip_from_world[0].x,clip_from_world[1].x,clip_from_world[2].x)),
                                    length(float3(clip_from_world[0].y,clip_from_world[1].y,clip_from_world[2].y)));
        // A projector intersecting the eye plane needs a conservative
        // fullscreen quad. Cull *fully* behind-camera footprints before
        // reaching that fallback, including when a trail of marks remains.
        float depth_span=kind>1.5 ? radius*length(float3(clip_from_world[0].w,clip_from_world[1].w,clip_from_world[2].w)):0.;
        float far_w=clip.w+depth_span;
        bool visible=(kind==1.) || (far_w>0 && all(abs(clip.xy)<=far_w+extent));
        if(rain) {
            float4 tail=project(p.axis.xyz);
            float pad=max(0.04,0.04*max(tail.w,clip.w));
            visible=min(clip.w,tail.w)>0.018 && all(min(abs(clip.xy),abs(tail.xy))<=max(clip.w,tail.w)+pad);
        }
        if (visible && p.origin.w>0 && p.color.a>0) {
            // Perspective w is forward depth. Orthographic views use normalized depth.
            float distance_m=eye.w==2. ? clip.z*64. : clip.w;
            uint bin=eye.w==0 ? 3u : (distance_m>50 ? 0u:(distance_m>15 ? 1u:(distance_m>5 ? 2u:3u)));
            if (!rain && b.acceleration.w>0) bin=4;
            if (kind>1.5) bin=5;
            uint at;
            InterlockedAdd(indices[bin],1u,at);
            // One reservation per lane at most. Modulo also bounds arbitrary
            // input counters, including near uint wrap, without collisions.
            indices[64+bin*4096+(at&4095u)]=id;
        }
    }
    particles[id]=p;
}
