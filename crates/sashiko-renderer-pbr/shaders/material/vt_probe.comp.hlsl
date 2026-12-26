// Verification only. Read identical address traces through a flat reference,
// an integer texture, and the shipping hierarchical resolver. Keep all output
// bytes observable, including the four independently generated planes.
cbuffer Probe : register(b0, space0) {
    uint4 test;  // 0 inline flat, 1 integer flat, 2 production, 3 plane check, 4 integer hierarchy
    uint4 view;  // virtual origin and span in finest texels
};
Texture2D<float4> atlas : register(t1, space0);
Texture2D<uint2> table : register(t2, space0);
#ifdef __spirv__
[[vk::image_format("rgba8")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<unorm float4> target : register(u0, space1);

uint integer_word(uint word) {
    uint w, h;
    table.GetDimensions(w,h);
    uint i = word >> 1u;
    uint2 v = table.Load(int3(i % w, min(i / w, h - 1u), 0));
    return (word & 1u) != 0u ? v.y : v.x;
}

// Keep dimension decoding, gradients, traversal and fallback identical.
// Switch only the location of the directory loads, uniformly per dispatch.
uint vt_word(Texture2D<float4> image, uint2 dims, uint word, uint kind);
uint probe_word(Texture2D<float4> image, uint2 dims, uint word, uint kind) {
    [branch] if (test.x == 4u) return integer_word(word);
    return vt_word(image, dims, word, kind);
}
#define SASHIKO_VT_WORD probe_word
#include "virtual_texture.hlsli"

// The comparison uses a 256 by 256 grid with a complete mip pyramid.
// The flat index on disk and in the reference image begins after the
// hierarchical table, and one page is always pinned at the root.
uint reference_slot(uint2 dims, uint2 tile, uint mip) {
    uint width = 256u >> mip;
    uint start = test.y + ((65536u - width * width) * 4u) / 3u;
    uint word = start + tile.y * width + tile.x;
    return test.x == 0u ? vt_word(atlas, dims, word, 1u) : integer_word(word);
}

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 screen, dims;
    target.GetDimensions(screen.x,screen.y);
    if (any(id.xy >= screen)) return;
    atlas.GetDimensions(dims.x,dims.y);
    uint2 pixel = id.xy;
    if (test.x == 3u) {
        screen.y /= 4u;
        pixel.y %= screen.y;
    }
    float2 scale = float2(view.zw) / float2(screen);
    float2 texel = float2(view.xy) + (float2(pixel) + 0.5) * scale;
    float2 uv = texel / float2(test.zw);
    float2 dx = float2(scale.x / float(test.z), 0.0);
    float2 dy = float2(0.0, scale.y / float(test.w));
    float2 pos = 0.5;
    if (test.x >= 2u) {
        VtLocation location = vt_resolve(atlas, dims, 1u, 0u, uv, dx, dy);
        pos = vt_plane(location, id.y / screen.y);
    } else {
        uint2 leaf = uint2(texel) / 120u;
        uint wanted = uint(clamp(log2(max(scale.x, scale.y)), 0.0, 8.0));
        [loop] for (uint mip = wanted; mip <= 8u; ++mip) {
            uint2 tile = leaf >> mip;
            uint v = mip == 8u ? 1u : reference_slot(dims, tile, mip);
            if (v != 0u) {
                uint cols = max(1u,dims.x / 128u);
                uint2 origin = uint2((v - 1u) % cols, (v - 1u) / cols) * 128u;
                pos = float2(origin + 4u) + texel / float(1u << mip) - float2(tile * 120u);
                break;
            }
        }
    }
    target[id.xy] = atlas.Load(int3(min(uint2(pos), dims - 1u), 0));
}
