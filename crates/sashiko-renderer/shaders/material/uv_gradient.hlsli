#ifndef SASHIKO_UV_GRADIENT
#define SASHIKO_UV_GRADIENT

struct UvGradient { float2 uv; float2 dx; float2 dy; };

#ifdef __SLANG__
// The pinned WGSL translator lacks a lowering for HLSL's coarse derivatives.
float2 material_uv_dx(float2 uv) { __intrinsic_asm "dpdxCoarse($0)"; }
float2 material_uv_dy(float2 uv) { __intrinsic_asm "dpdyCoarse($0)"; }
#endif

// Keep raster coverage, shading and feedback on the same mip policy.
// Evaluate before divergent discards. Visibility compute supplies its own gradients.
UvGradient material_uv_gradient(float2 uv) {
#ifdef __SLANG__
    UvGradient g = {uv, material_uv_dx(uv), material_uv_dy(uv)};
#else
    UvGradient g = {uv, ddx_coarse(uv), ddy_coarse(uv)};
#endif
    return g;
}

#endif
