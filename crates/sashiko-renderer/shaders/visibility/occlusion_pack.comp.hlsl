#include "dispatch_sizes.hlsli"

// The indexed encoder still owns the native commands. Only the instance
// counts and a page-aligned camera transform stream change between phases.
struct Transform { uint4 rows[6]; };
StructuredBuffer<uint2> results : register(t0);
StructuredBuffer<uint> heads : register(t1);
StructuredBuffer<Transform> source : register(t2);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<Transform> packed : register(u3);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<uint> counts : register(u4);

[numthreads(64,1,1)]
void main(uint id : SV_DispatchThreadID) {
    uint n,commands,transforms,dst,words;
    ARRAY_SIZE(results,0,8,n);
    ARRAY_SIZE(heads,1,4,commands);
    ARRAY_SIZE(source,2,96,transforms);
    ARRAY_SIZE(packed,3,96,dst);
    ARRAY_SIZE(counts,4,4,words);
    // 64 groups of 64 lanes. Descriptor lengths, including the padding,
    // determine the complete write footprint independently of scene data.
    for (uint i=id;i<words;i+=4096u) {
        uint count=0u;
        // The retest has two sets of the same bounded draw templates.
        // Their counts select color and depth repair respectively.
        uint draw=i<commands?i:i-commands;
        if (draw<commands) {
            uint head=heads[draw];
            if (head<n) {
                uint bits=results[head].x;
                count=i<commands?(bits>>8)&255u:bits>>16;
            }
        }
        counts[i]=count;
    }
    for (uint i=id;i<dst;i+=4096u) {
        uint at=0u;
        if (i<n) at=results[i].y;
        packed[i]=source[min(at,transforms-1u)];
    }
}
