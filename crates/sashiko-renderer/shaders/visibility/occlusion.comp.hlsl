// One object per lane. A run of identical geometry never straddles a group.
// Both tests use the jittered projection of the depth they actually sample.
cbuffer View : register(b0) {
    float4 columns[4];
    float2 extent;
    float2 unused;
};
struct Candidate {
    float3 lo;
    uint segment;
    float3 hi;
    uint firstTransform;
};
StructuredBuffer<Candidate> candidates : register(t1);
Texture2D<float4> fine : register(t2);
Texture2D<float4> coarse : register(t3);
#ifdef RETEST
StructuredBuffer<uint2> early : register(t4);
#endif
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<uint2> results : register(u5);

// A box crossing the near plane, the eye or a non-finite projection stays
// visible. Testing a superset of the pixels is safe even at a clipped edge.
bool hidden(Candidate box) {
    float3 center=box.lo*0.5+box.hi*0.5;
    float3 radius=box.hi*0.5-box.lo*0.5;
    float4 c=columns[3]+columns[0]*center.x+columns[1]*center.y+columns[2]*center.z;
    float4 x=columns[0]*radius.x, y=columns[1]*radius.y, z=columns[2]*radius.z;
    float4 span=abs(x)+abs(y)+abs(z);
    float4 a=c-span, b=c+span;
    if (!(a.w>0. && a.z>0.) || !all(isfinite(a)) || !all(isfinite(b))) return false;
    float2 lo=min(a.xy/a.w,a.xy/b.w);
    float2 hi=max(b.xy/a.w,b.xy/b.w);
    if (any(lo>=1.) || any(hi<=-1.)) return false;
    float2 first=(lo*.5+.5)*extent-1.;
    float2 last=(hi*.5+.5)*extent+1.;
    bool small=all(last-first<=16.);
    float tile=small?4.:16.;
    uint w,h;
    if (small) fine.GetDimensions(w,h);
    else coarse.GetDimensions(w,h);
    uint2 from=uint2(clamp(floor(first/tile),0.,float2(w-1,h-1)));
    uint2 to=uint2(clamp(floor(last/tile),0.,float2(w-1,h-1)));
    if (any(to<from) || any(to-from>7u)) return false;

    // The nearest z/w is attained at a corner. Do not separate the z and
    // w extrema: that would badly overestimate depth variation in perspective.
    float nearest=0.;
    [unroll] for (uint i=0;i<8;i++) {
        float2 q=c.zw+((i&1u)?x.zw:-x.zw)+((i&2u)?y.zw:-y.zw)+((i&4u)?z.zw:-z.zw);
        if (!(q.y>0.)) return false;
        nearest=max(nearest,1.-q.x/q.y);
    }
    // world_z stores the farthest 1-z. Bias toward survival for FP16 rounding,
    // depth interpolation and the different order of vertex and box math.
    float guard=nearest*1.003+0.000003;
    for (uint j=from.y;j<=to.y;j++) for (uint k=from.x;k<=to.x;k++) {
        int3 at=int3(k,j,0);
        float d;
        [branch] if (small) d=fine.Load(at).x;
        else d=coarse.Load(at).x;
        if (!(d>guard)) return false;
    }
    return true;
}

groupshared uint masks[2];

uint below(uint n) {
    return n>=32u?0xffffffffu:((1u<<(n&31u))-1u);
}

// Select the kth set bit. All writes have a unique lane even for invalid
// segment words. The output order matches CPU batching, including depth ties.
uint select_bit(uint bits, uint k) {
    [loop] for (uint i=0;i<min(k,31u);i++) bits&=bits-1u;
    return firstbitlow(bits);
}

[numthreads(64,1,1)]
void main(uint id : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    if (lane<2u) masks[lane]=0u;
    GroupMemoryBarrierWithGroupSync();
    Candidate box=candidates[id];
    uint state=0u;
#ifdef RETEST
    uint prior=early[id].x;
    state=prior&1u;
    [branch] if (state==0u && (box.segment&0x1000u)!=0u)
        state=hidden(box)?0u:2u;
#else
    [branch] if ((box.segment&0x1000u)==0u || !hidden(box)) state=1u;
#endif
    if (state!=0u) InterlockedOr(masks[lane>>5],1u<<(lane&31u));
    GroupMemoryBarrierWithGroupSync();

    uint start=box.segment&63u;
    uint end=min(start+1u+((box.segment>>6)&63u),64u);
    uint low=masks[0]&below(end)&~below(start);
    uint high=masks[1]&below(max(end,32u)-32u)&~below(max(start,32u)-32u);
    uint n=countbits(low), total=n+countbits(high);
    uint index=0u;
    uint k=lane-start;
    if (k<total) {
        uint source=k<n?select_bit(low,k):32u+select_bit(high,k-n);
        index=box.firstTransform+source-start;
    }
    // Keep color in the original order, including equal-depth ties. Only
    // runs with a new survivor need to contribute to the second depth pass.
    uint depth=0u;
#ifdef RETEST
    if (total>(prior>>8)) depth=total;
#endif
    // x describes the original candidate, y the compacted destination lane.
    results[id]=uint2((depth<<16)|(total<<8)|state,index);
}
