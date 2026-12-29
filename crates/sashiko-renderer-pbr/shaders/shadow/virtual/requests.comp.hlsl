// One bit per virtual 128x128 page. Each level covers 128x128 pages.
#include "grid.hlsli"
Texture2D<float> depth_image : register(t1);
RWStructuredBuffer<uint> requested : register(u2);

// 8 * 128 * 128 bits. A screen tile usually sees only a handful of pages,
// especially at the coarsest levels. Combine identical requests locally
// before contending with other tiles for those same device words.
groupshared uint tile_mask[4096];

void mark_receiver(float3 position, inout uint4 previous) {
    float distance = length(position - eye_distance.xyz);
    if (!(distance <= eye_distance.w)) return;
    float2 light_uv = float2(dot(light_x.xyz, position), dot(light_y.xyz, position));
    // A negative bias can select a grid smaller than the receiver distance.
    // Walk outward until the receiver and its full normal offset fit, then
    // compact requests may jump to the coarsest safety net.
    uint next = virtual_receiver_level(distance * light_x.w);
    bool compact = light_y.w != 0.0;
    [loop] while (next < 8u) {
        uint level = next++;
        float2 texel = virtual_page_texel(light_uv, level, page_origin[level].xy);
        if (!all(texel >= 0.0) || !all(texel < 16384.0)) continue;
        // The normal bias may move the centre onto a different page.
        // All PCF taps live in the centre page and its rasterized gutter.
        float radius = shadow_bias.z;
        if (compact && level < 7u && all(texel >= radius) && all(texel + radius < 16384.0)) next = 7u;
        uint2 lo = uint2(max(texel - radius, 0.0)) >> 7;
        uint2 hi = min(uint2(min(texel + radius, 16384.0)) >> 7, 127u);
        // Most footprints fit inside one page.
        if (all(lo == hi)) {
#ifndef __spirv__
            // Adjacent pixels often repeat the same coarse page. The tile
            // mask is only ORed until the next barrier. A lane can skip its
            // own repeated writes without reading the shared word.
            if (level >= 4u) {
                uint page = lo.y * 128u + lo.x;
                if (previous[level - 4u] == page) continue;
                previous[level - 4u] = page;
            }
#endif
            uint word = level * 512u + lo.y * 4u + (lo.x >> 5);
            InterlockedOr(tile_mask[word], 1u << (lo.x & 31u));
            continue;
        }
        // Four words per row and 512 per level. Clamp before converting
        // to page coordinates so even large offsets stay in the mask.
        // Mark the inclusive span, clipping both ends in a shared word.
        uint first = lo.x >> 5;
        uint last = hi.x >> 5;
        uint left = 0xffffffffu << (lo.x & 31u);
        uint right = 0xffffffffu >> (31u - (hi.x & 31u));
        for (uint y = lo.y; y <= hi.y; ++y) {
            for (uint x = first; x <= last; ++x) {
                uint mask = x == first ? left : 0xffffffffu;
                if (x == last) mask &= right;
                InterlockedOr(tile_mask[level * 512u + y * 4u + x], mask);
            }
        }
    }
}

[numthreads(16, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 lane : SV_GroupThreadID, uint index : SV_GroupIndex) {
    uint w, h;
    depth_image.GetDimensions(w, h);
    const uint2 size = uint2(16, 8);
    for (uint i = index; i < 4096; i += size.x * size.y) tile_mask[i] = 0;
    GroupMemoryBarrierWithGroupSync();

    // Partition whole 16x8 blocks among the fixed 32x32 workgroups. The
    // half-open rectangles meet even for tiny images or partial last blocks.
    uint2 extent = uint2(w, h);
    uint2 blocks = (extent + size - 1) / size;
    uint2 start = (blocks * group.xy / 32) * size + lane.xy;
    uint2 end = min((blocks * (group.xy + 1) / 32) * size, extent);
    // One lane-local entry per level 4..7. The sentinel cannot name
    // any of the 128x128 pages. SPIR-V eliminates the unused state.
    uint4 previous = 0xffffffffu;
    for (uint y = start.y; y < end.y; y += size.y) {
        for (uint x = start.x; x < end.x; x += size.x) {
            float depth = depth_image.Load(int3(x, y, 0));
            if (!(depth >= 0.0 && depth < 1.0)) continue;
            float4 world = receiver_world(uint2(x, y), uint2(w, h), depth);
            if (abs(world.w) > 1e-20) mark_receiver(world.xyz / world.w, previous);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint i = index; i < 4096; i += size.x * size.y) {
        uint bits = tile_mask[i];
        if (bits != 0) InterlockedOr(requested[i], bits);
    }
}
