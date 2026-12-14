#include "world.hlsli"
StructuredBuffer<Plant> source : register(t1);
#ifdef PATCH
cbuffer PatchData : register(b3) { uint4 block; };
#endif
RWStructuredBuffer<Plant> instances : register(u2);
[numthreads(WORLD_GROUP_SIZE,1,1)]
void main(uint i : SV_DispatchThreadID) {
#ifdef PATCH
    instances[(block.x & (WORLD_CAPACITY/WORLD_BLOCK_SIZE-1u))*WORLD_BLOCK_SIZE + i] = source[i];
#else
    instances[i] = source[i];
#endif
}
