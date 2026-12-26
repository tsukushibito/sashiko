#ifndef SASHIKO_UV_GRADIENT
#define SASHIKO_UV_GRADIENT

struct UvGradient { float2 uv; float2 dx; float2 dy; };

// Keep raster coverage, shading and feedback on the same mip policy.
// Evaluate before divergent discards. Visibility compute supplies its own gradients.
UvGradient material_uv_gradient(float2 uv) {
    UvGradient g = {uv, ddx_coarse(uv), ddy_coarse(uv)};
    return g;
}

#endif
