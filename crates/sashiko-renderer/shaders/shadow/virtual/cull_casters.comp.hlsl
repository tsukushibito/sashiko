#include "grid.hlsli"

StructuredBuffer<uint4> owners : register(t1);
// One rectangle (minX, minY, exclusive maxX, exclusive maxY) per clip level.
StructuredBuffer<uint4> rectangles : register(t2);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<uint> lists : register(u3);
groupshared uint count;

#ifdef VSM_MESHLETS
// Each workgroup first builds the conservative object list. Its first 32
// lanes intersect one tight light-space AABB each, against dirty pages only.
groupshared uint dirty[VSM_CAPACITY];
groupshared uint instances[32];

void refine(uint group, uint lane, uint base) {
    uint record = group * 48;
    uint order = rectangles[record + 40 + lane / 4][lane % 4];
    float4 bounds = asfloat(rectangles[record + 8 + lane]);
    uint dst = base + 1024 + lane * 32;
    uint n = 0;
    uint pair = 0;
    const float gutter = float(VSM_GUTTER) / 128.0;
    if (order < 32) {
        for (uint j = 0; j < min(count, VSM_CAPACITY); ++j) {
            uint slot = dirty[j];
            uint4 owner = owners[slot]; // populated only for valid dirty owners
            float scale = 25.0 / float(1u << (owner.x - 1));
            float2 page = float2(asint(owner.yz));
            if (any(bounds.zw * scale + gutter < page) ||
                any(bounds.xy * scale - gutter >= page + 1.0)) continue;
            if (n == 62) { ++n; break; }
            if ((n & 1) == 0) pair = slot;
            else lists[dst + 1 + n / 2] = pair | (slot << 16);
            ++n;
        }
    } else if (order != 0xffffffffu) {
        n = 63; // split-only or sort-only
    }
    if (n < 62 && (n & 1) != 0) lists[dst + 1 + n / 2] = pair;
    for (uint k = 1 + (n + 1) / 2; k < 32; ++k) lists[dst + k] = 0;
    // If the parent list is required, no compact entries are read.
    if (n == 63 && order >= 32) {
        for (uint k = 1; k < 32; ++k) lists[dst + k] = 0;
    }
    lists[dst] = n;
    instances[lane] = (n > 62) ? count : n;
}
#endif

// One group owns a 4 KiB list. Index zero holds the GPU instance count.
// Compact only dirty intersecting pages; stationary casters can issue zero
// instances without launching any vertex threads.
[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
#ifdef VSM_MESHLETS
    uint base = group.x * 2048;
    uint first = group.x * 48;
#else
    uint base = group.x * 1024;
    uint first = group.x * 8;
#endif
    if (lane == 0) count = 0;
    GroupMemoryBarrierWithGroupSync();
    uint mask = 0;
    // At each step adjacent lanes read adjacent owners. Decode the same
    // strided mask below when writing the compact list.
    for (uint bit = 0; bit < 16; ++bit) {
        uint slot = bit * 64 + lane;
        if (slot >= VSM_CAPACITY) break;
        uint4 owner = owners[slot];
        if (owner.w == 0 || owner.x == 0 || owner.x > 8) continue;
        uint level = owner.x - 1;
        uint2 page = owner.yz - asuint(page_origin[level].xy);
        uint4 rect = rectangles[first + level];
        if (all(page >= rect.xy) && all(page < rect.zw)) mask |= (1u << bit);
    }
    uint start = 0;
    if (mask != 0) InterlockedAdd(count, countbits(mask), start);
    GroupMemoryBarrierWithGroupSync();
    if (lane == 0) lists[base] = count;
    while (mask != 0) {
        uint bit = firstbitlow(mask);
        uint selected = bit * 64 + lane;
#ifdef VSM_MESHLETS
        dirty[start] = selected;
#endif
        lists[base + 1 + start++] = selected;
        mask &= mask - 1;
    }
#ifdef VSM_MESHLETS
    for (uint i = 1 + count + lane; i < 992; i += 64) lists[base + i] = 0;
    GroupMemoryBarrierWithGroupSync();
    if (lane < 32) refine(group.x, lane, base);
    GroupMemoryBarrierWithGroupSync();
    if (lane < 32) {
        uint order = rectangles[first + 40 + lane / 4][lane % 4];
        lists[base + 992 + lane] = order == 0xffffffffu ? 0 : instances[order & 31];
    }
#else
    for (uint i = 1 + count + lane; i < 1024; i += 64) lists[base + i] = 0;
#endif
}
