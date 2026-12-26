StructuredBuffer<uint> lists : register(t0);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<uint> counts : register(u1);

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
#ifdef VSM_MESHLETS
    counts[id.x] = lists[(id.x / 32) * 2048 + 992 + (id.x & 31)];
#else
    counts[id.x] = lists[id.x * 1024];
#endif
}
