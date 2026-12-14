#include "world.hlsli"
StructuredBuffer<Plant> source : register(t1);
#ifdef PATCH
cbuffer PatchData : register(b3) { uint4 block; };
#endif
RWStructuredBuffer<Plant> instances : register(u2);
[numthreads(64,1,1)]
void main(uint i : SV_DispatchThreadID) {
#ifdef PATCH
    instances[(block.x & 15u)*256u + i] = source[i];
#else
    instances[i] = source[i];
#endif
}
