RWStructuredBuffer<uint> ids : register(u0);
[numthreads(64,1,1)]
void main(uint i : SV_DispatchThreadID) { ids[i]=0; }
