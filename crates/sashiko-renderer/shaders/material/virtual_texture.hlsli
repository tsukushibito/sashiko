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

// Return a physical coordinate in texels, with centers at i + 0.5.
// Each directory has its own pinned root. Select parents from the leaf
// coordinates, even when flooring an odd mip dimension shifts the last
// texel. The gutter covers this sub-texel difference in the sampled level.
float2 vt_position(Texture2D<float4> atlas, uint2 dims, uint tag, uint directory,
                   float2 uv, float2 dx, float2 dy) {
    uint kind = tag & 7u;
    uint2 pixels = max(uint2(vt_word(atlas, dims, directory, kind),
                             vt_word(atlas, dims, directory + 1u, kind)), 1u);
    dx *= float2(pixels);
    dy *= float2(pixels);
    uint wanted = uint(clamp(0.5 * log2(max(1.0, max(dot(dx,dx), dot(dy,dy)))), 0.0, 10.0));
    float2 unit = float2((tag & 8u) != 0u ? frac(uv.x) : saturate(uv.x),
                         (tag & 16u) != 0u ? frac(uv.y) : saturate(uv.y));
    uint2 tiles = (pixels + 119u) / 120u;
    uint2 leaf = min(uint2(unit * float2(pixels)), pixels - 1u) / 120u;
    uint start = directory + 2u;
    [loop] for (uint mip = 0u; mip <= 10u; ++mip) {
        bool root = all(tiles == 1u);
        if (mip >= wanted || root) {
            uint2 size = max(pixels >> mip, 1u);
            float2 pos = unit * float2(size);
            uint2 tile = leaf >> mip;
            uint entry = root && kind != 6u ? 1u :
                vt_word(atlas, dims, start + tile.y * tiles.x + tile.x, kind);
            if (entry != 0u) {
                uint cols = max(dims.x / 128u, 1u);
                uint2 origin = uint2((entry-1u) % cols, (entry-1u) / cols) * 128u;
                // BC edge blocks can include unspecified padding after the last
                // logical texel. Lightmaps carry their own bilinear border.
                if (kind != 6u) {
                    if ((tag & 8u) == 0u) pos.x = clamp(pos.x, 0.5, float(size.x) - 0.5);
                    if ((tag & 16u) == 0u) pos.y = clamp(pos.y, 0.5, float(size.y) - 0.5);
                }
                return float2(origin + 4u) + pos - float2(tile * 120u);
            }
        }
        start += tiles.x * tiles.y;
        tiles = (tiles + 1u) >> 1u;
    }
    return float2(4.5, 4.5);
}

float4 material_texel(Texture2D<float4> tex, SamplerState state, uint flags,
                      float2 uv, float2 dx, float2 dy) {
    uint tag = flags & 31u;
    if (tag == 0u) return tex.SampleGrad(state, uv, dx, dy);
    uint2 dims;
    tex.GetDimensions(dims.x, dims.y);
    return tex.SampleLevel(state, vt_position(tex, dims, tag, 0u, uv, dx, dy) / float2(dims), 0.0);
}
#endif
