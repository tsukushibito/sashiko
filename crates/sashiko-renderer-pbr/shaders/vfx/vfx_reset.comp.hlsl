// Six 4096-entry lists and 64 padded counters for the indirect encoder.
RWStructuredBuffer<uint> indices : register(u0);
[numthreads(64,1,1)]
void main(uint id : SV_DispatchThreadID) {
    indices[id] = 0;
}
