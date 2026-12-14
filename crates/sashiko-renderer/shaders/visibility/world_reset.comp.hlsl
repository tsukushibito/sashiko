#include "world_layout.hlsli"
RWStructuredBuffer<uint> ids : register(u0);
[numthreads(WORLD_GROUP_SIZE,1,1)]
void main(uint i : SV_DispatchThreadID) { ids[i]=0; }
