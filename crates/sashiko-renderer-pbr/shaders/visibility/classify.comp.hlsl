#include "pixel_list.hlsli"
Texture2D<uint2> ids : register(t0,space0);
RWByteAddressBuffer groups : register(u1,space0);
RWStructuredBuffer<VisiblePixel> pixels : register(u2,space0);

// Reserve one span for pixels of the same surface in an 8x8 tile. This
// keeps nearby samples together and reduces contention on large surfaces.
// Different tags that hash to the same bin still use the global counter.
groupshared uint tags[64];
groupshared uint counts[64];
#ifdef SCATTER_PIXELS
groupshared uint starts[64];
#endif

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    uint2 size;
    ids.GetDimensions(size.x,size.y);
    // Fit a linear index in uint even on an unusually large device.
    size = min(size, 65535u);
    bool inside = all(id.xy < size);
    uint address = id.y * size.x + id.x;
    uint entries, bytes;
    ARRAY_SIZE(pixels,2,PIXEL_BYTES,entries);
    BYTE_SIZE(groups,1,bytes);
#ifndef SCATTER_PIXELS
    // Initialize the entire bound list even for a larger-than-needed range.
    uint step = size.x * size.y;
    for (uint i = address; inside && i < entries;) {
        pixels[i] = (VisiblePixel)0;
        if (step >= entries - i) break;
        i += step;
    }
#endif
    uint tag = 0u;
    if (inside && address < entries) tag = ids.Load(int3(id.xy,0)).x >> 10u;
    uint group = tag - 1u;
    bool valid = group < bytes / GROUP_BYTES;
    uint bin = group & 63u;
    tags[lane] = 0u;
    counts[lane] = 0u;
    GroupMemoryBarrierWithGroupSync();
    bool sharedBin = false;
    uint local = 0u;
    if (valid) {
        uint owner;
        InterlockedCompareExchange(tags[bin],0u,tag,owner);
        sharedBin = owner == 0u || owner == tag;
        if (sharedBin) InterlockedAdd(counts[bin],1u,local);
    }
    GroupMemoryBarrierWithGroupSync();

    uint at = group * GROUP_BYTES;
    uint offset = 0u;
    if (valid && local == 0u) {
        uint span = sharedBin ? counts[bin] : 1u;
#ifdef SCATTER_PIXELS
        groups.InterlockedAdd(at+8u,span,offset);
        if (sharedBin) starts[bin] = offset;
#else
        groups.InterlockedAdd(at,span);
#endif
    }
#ifdef SCATTER_PIXELS
    // Partial edge tiles and background lanes also reach every barrier.
    GroupMemoryBarrierWithGroupSync();
    if (!valid) return;
    if (sharedBin) offset = starts[bin] + local;
    uint start = groups.Load(at+4u);
    if (start >= entries || offset >= entries - start) return;
    uint slot = start + offset;
    // The scan makes ranges disjoint. Exchange also keeps this module
    // race-free for an independently submitted, malformed group table.
    uint previous;
    InterlockedExchange(pixels[slot].position,address,previous);
    InterlockedExchange(pixels[address].one_based_slot,slot+1u,previous);
#endif
}
