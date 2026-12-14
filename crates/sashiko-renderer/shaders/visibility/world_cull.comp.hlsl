#include "world.hlsli"
RWStructuredBuffer<Plant> instances : register(u1);
RWStructuredBuffer<uint> ids : register(u2);
#ifdef OCCLUSION
Texture2D<float4> pyramid : register(t3);
bool hidden(float4 clip, float4 span, float3 half_box) {
    float4 a=clip-span, b=clip+span;
    if (a.w<=0. || a.z<=0.) return false;
    // Bound every point, including the moving tips. Expand by a full pixel.
    float2 lo=min(a.xy/a.w,a.xy/b.w);
    float2 hi=max(b.xy/a.w,b.xy/b.w);
    uint w,h;
    pyramid.GetDimensions(w,h);
    uint2 first=uint2(clamp(floor(((lo*.5+.5)*screen.xy-1.)/16.),0.,float2(w-1,h-1)));
    uint2 last=uint2(clamp(floor(((hi*.5+.5)*screen.xy+1.)/16.),0.,float2(w-1,h-1)));
    if(any(last<first) || any(last-first>3)) return false;
    // z and w are strongly correlated in perspective. Extrema of z/w
    // on a box with positive w occur at corners.
    float nearest=0.;
    [unroll] for(uint i=0;i<8;i++) {
        float3 s=half_box*float3((i&1)?1.:-1.,(i&2)?1.:-1.,(i&4)?1.:-1.);
        float4 q=clip+columns[0]*s.x+columns[1]*s.y+columns[2]*s.z;
        nearest=max(nearest,1.-q.z/q.w);
    }
    // Two roundings to half, plus a conservative floor for denormals.
    float guard=nearest*1.003+0.000003;
    for(uint y=first.y;y<=last.y;y++) for(uint x=first.x;x<=last.x;x++)
        if (pyramid.Load(int3(x,y,0)).x<=guard) return false;
    return true;
}
#endif
void append_id(uint bin,uint id,uint coverage,uint detail) {
    uint at;
    InterlockedAdd(ids[bin],1u,at);
    ids[64+bin*4096+(at&4095u)]=id|(coverage<<12)|(detail<<20);
}
[numthreads(64,1,1)]
void main(uint i : SV_DispatchThreadID) {
    Plant p=instances[i];
    float height=p.base_height.w;
    if (height<=0.) return;
    float3 center=p.base_height.xyz+float3(0,height*.5,0);
    float distance_m=length(center-eye_time.xyz);
    float limit=p.width_sway_range_kind.z;
    float weight=saturate((limit-distance_m)*8./limit);
    if (p.group.w!=0.) {
        float blend=saturate((1.1-length(p.group.xyz-eye_time.xyz)/abs(p.group.w))*5.);
        weight*=p.group.w>0.?blend:1.-blend;
    }
    // A stable per-instance rank keeps density stable across slot moves.
    if (p.width_sway_range_kind.w==0.) {
        uint rank=(asuint(p.base_height.x)*2654435761u ^ asuint(p.base_height.z)*2246822519u)>>24;
        weight*=saturate((tuning.x-float(rank)/256.)*16.);
    }
    uint coverage=uint(saturate(weight)*255.+.5);
    if (coverage==0) return;
    float4 clip=project(center);
    float width=p.width_sway_range_kind.x;
    float horizontal=width+abs(p.width_sway_range_kind.y);
    float4 span=horizontal*(abs(columns[0])+abs(columns[2]))+height*.5*abs(columns[1])+0.0001;
    float4 b=clip+span, a=clip-span;
    if (b.w<=0 || any(a.xy>b.w) || any(b.xy< -b.w) || b.z<0 || a.z>b.w) return;
#ifdef OCCLUSION
    if(hidden(clip,span,float3(horizontal,height*.5,horizontal))) return;
#endif
    float pixels=width*screen.z/max(clip.w,.01);
    float previous=tuning.y!=0.?0.:p.albedo.w;
    float ratio=pixels/screen.w;
    float state=ratio>1.12?1.:(ratio<.88?-1.:previous);
    instances[i].albedo.w=state;
    uint detail=uint(saturate((ratio-1.)*2.+.5+.08*state)*255.+.5);
    uint material=p.width_sway_range_kind.w==0.?0u:2u;
    if (detail>0) append_id(material,i,coverage,detail);
    if (detail<255) append_id(material+1,i,coverage,detail);
}
