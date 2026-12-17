#include "dispatch_sizes.hlsli"
RWByteAddressBuffer groups : register(u0,space0);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWByteAddressBuffer commands : register(u1,space0);

// One ordered scan over draw groups, not over pixels. Empty groups have
// zero X workgroups. Large groups spill to Y at the portable dispatch limit.
[numthreads(1,1,1)]
void main() {
    uint bytes, count;
    BYTE_SIZE(groups,0,bytes);
    BYTE_SIZE(commands,1,count);
    count /= 12u;
    uint start = 0u;
    for (uint i = 0u; i < count; ++i) {
        uint n = 0u;
        if (i < bytes / GROUP_BYTES) {
            uint at = i * GROUP_BYTES;
            n = min(groups.Load(at), 0xffffffffu - start);
            groups.Store3(at, uint3(n,start,0u));
            start += n;
        }
        uint blocks = n / 64u + uint((n & 63u) != 0u);
        commands.Store3(i*12u,uint3(min(blocks,65535u), max(1u,(blocks+65534u)/65535u), 1u));
    }
}
