#include "raster_abi.hlsli"
#include "uv_gradient.hlsli"

// The feedback raster can be smaller than the color raster. Correct the
// *unwrapped* gradients before selecting the same level as the PBR sampler.
float4 main(BISTRO_LOCATION(0) float2 uv : TEXCOORD0,
            BISTRO_LOCATION(1) nointerpolation uint4 page : TEXCOORD1,
            BISTRO_LOCATION(2) nointerpolation float2 scale : TEXCOORD2) : SV_Target0 {
    UvGradient grad = material_uv_gradient(uv);
    float2 dx = grad.dx * float2(page.xy) * scale.x;
    float2 dy = grad.dy * float2(page.xy) * scale.y;
    uint mip = min(page.w >> 16u, uint(0.5 * log2(max(1.0, max(dot(dx,dx), dot(dy,dy))))));
    if (page.z == 0u) return 0.0;
    uint inner = max(1u, page.w & 65535u);
    uint2 dims = page.xy;
    float2 coord = float2((page.z & 65536u) != 0u ? frac(uv.x) : saturate(uv.x),
                          (page.z & 131072u) != 0u ? frac(uv.y) : saturate(uv.y));
    uint2 tile = (min(uint2(coord * float2(dims)), dims - 1u) / inner) >> mip;
    uint width = ((page.x - 1u) / inner >> mip) + 1u;
    uint word = (page.z << 20u) | (mip << 16u) | (tile.y * width + tile.x);
    return float4(uint4(word, word >> 8u, word >> 16u, word >> 24u) & 255u) / 255.0;
}
