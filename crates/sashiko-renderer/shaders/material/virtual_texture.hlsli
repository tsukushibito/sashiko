#ifndef SASHIKO_VIRTUAL_TEXTURE
#define SASHIKO_VIRTUAL_TEXTURE

// AtlasLayout stores one u16 per independently writable block, bottom row
// first. Loads from an sRGB view already went through the transfer function.
// Restore the endpoint before rounding to 8 bits (RGBA) or 565 (BC1/3).
uint vt_word(Texture2D<float4> atlas, uint2 dims, uint word, uint kind) {
    uint edge = kind >= 3u && kind <= 5u ? 4u : 1u;
    uint row = min((word * edge / dims.x + 1u) * edge, dims.y);
    float4 v = atlas.Load(int3(word * edge % dims.x, dims.y - row, 0));
    if (kind == 6u) return uint(clamp(v.r, 0.0, 65535.0));
    float3 c = saturate(v.rgb);
    if (kind == 2u || kind == 4u) {
        float3 hi = 1.055 * pow(c, 1.0 / 2.4) - 0.055;
        c = lerp(c * 12.92, hi, float3(step(0.0031308, c)));
    }
    if (kind == 3u || kind == 4u) {
        uint3 bits = uint3(round(c * float3(31.0, 63.0, 31.0)));
        return (bits.r << 11u) | (bits.g << 5u) | bits.b;
    }
    uint2 bytes = uint2(round(c.rg * 255.0));
    return bytes.r | (bytes.g << 8u);
}

// A verification or custom consumer may supply the same 16-bit word
// layout through another resource. Material shaders retain a single image.
#ifndef SASHIKO_VT_WORD
#define SASHIKO_VT_WORD vt_word
#endif

// AtlasLayout stores compact heads for each mip. A head packs the relative
// offset in 14 bits and the number of 16x16 directory levels in two bits.
// A missing branch falls back to its exact parent in the next coarser mip.
uint vt_entry(Texture2D<float4> atlas, uint2 dims, uint kind, uint directory,
              uint mip, uint2 tile, uint width) {
    uint head = SASHIKO_VT_WORD(atlas, dims, directory + 4u + mip, kind);
    uint shift = (head >> 14u) * 4u;
    uint2 top = tile >> shift;
    uint cols = ((width - 1u) >> shift) + 1u;
    uint word = directory + (head & 16383u) + top.y * cols + top.x;
    uint entry = SASHIKO_VT_WORD(atlas, dims, word, kind);
    [loop] while (shift > 0u && entry != 0u) {
        shift -= 4u;
        uint2 local = (tile >> shift) & 15u;
        entry = SASHIKO_VT_WORD(atlas, dims, entry * 256u + local.y * 16u + local.x, kind);
    }
    return entry;
}

// One resolution per sample footprint. All planes share the result and
// occupy consecutive vertical slices of the same physical slot.
struct VtLocation {
    float2 texel;
    float2 resolution; // Actual mip after walking to a resident parent.
    uint side;
    uint planes;
};
float2 vt_plane(VtLocation location, uint plane) {
    return location.texel + float2(0.0, float(min(plane, location.planes - 1u) * location.side));
}
VtLocation vt_resolve(Texture2D<float4> atlas, uint2 dims, uint tag, uint directory,
                       float2 uv, float2 dx, float2 dy) {
    uint kind = tag & 7u;
    uint2 low = uint2(SASHIKO_VT_WORD(atlas, dims, directory, kind),
                      SASHIKO_VT_WORD(atlas, dims, directory + 1u, kind));
    uint high = SASHIKO_VT_WORD(atlas, dims, directory + 2u, kind);
    uint flags = SASHIKO_VT_WORD(atlas, dims, directory + 3u, kind);
    uint2 pixels = max(low | (uint2(high & 255u, high >> 8u) << 16u), 1u);
    VtLocation location;
    location.side = 128u << ((flags >> 5u) & 1u);
    location.planes = ((flags >> 6u) & 3u) + 1u;
    uint inner = location.side - 8u;
    uint root = min(flags & 31u, 16u);
    dx *= float2(pixels);
    dy *= float2(pixels);
    uint wanted = uint(clamp(0.5 * log2(max(1.0, max(dot(dx,dx), dot(dy,dy)))), 0.0, float(root)));
    float2 unit = float2((tag & 8u) != 0u ? frac(uv.x) : saturate(uv.x),
                         (tag & 16u) != 0u ? frac(uv.y) : saturate(uv.y));
    uint2 leaf = min(uint2(unit * float2(pixels)), pixels - 1u) / inner;
    uint last = (pixels.x - 1u) / inner;
    [loop] for (uint mip = wanted; mip <= root; ++mip) {
        uint2 tile = leaf >> mip;
        uint entry = mip == root && kind != 6u ? 1u :
            vt_entry(atlas, dims, kind, directory, mip, tile, (last >> mip) + 1u);
        if (entry != 0u) {
            uint2 size = max(pixels >> mip, 1u);
            float2 pos = unit * float2(size);
            uint cols = max(dims.x / location.side, 1u);
            uint slot = entry - 1u;
            uint2 origin = uint2(slot % cols, (slot / cols) * location.planes) * location.side;
            // BC padding after a partial final block need not be defined.
            // Lightmaps carry a bilinear border of their own.
            if (kind != 6u) {
                if ((tag & 8u) == 0u) pos.x = clamp(pos.x, 0.5, float(size.x) - 0.5);
                if ((tag & 16u) == 0u) pos.y = clamp(pos.y, 0.5, float(size.y) - 0.5);
            }
            location.texel = float2(origin + 4u) + pos - float2(tile * inner);
            location.resolution = float2(size);
            return location;
        }
    }
    location.texel = float2(4.5, 4.5);
    location.resolution = 1.;
    return location;
}
float2 vt_position(Texture2D<float4> atlas, uint2 dims, uint tag, uint directory,
                   float2 uv, float2 dx, float2 dy) {
    return vt_resolve(atlas, dims, tag, directory, uv, dx, dy).texel;
}
#endif
