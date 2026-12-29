// Texture coordinates, explicit derivatives and tangent-space conventions
// shared by the stock and generated raster and visibility programs.
#ifndef SASHIKO_MATERIAL_SAMPLING
#define SASHIKO_MATERIAL_SAMPLING
#include "uv_gradient.hlsli"
#include "virtual_texture.hlsli"
#include "raster_abi.hlsli"

UvGradient transform_uv(UvGradient g, float3 u, float3 v) {
    UvGradient r;
    r.uv = float2(dot(g.uv,u.xy)+u.z, dot(g.uv,v.xy)+v.z);
    r.dx = float2(dot(g.dx,u.xy), dot(g.dx,v.xy));
    r.dy = float2(dot(g.dy,u.xy), dot(g.dy,v.xy));
    return r;
}

float4 material_texel(Texture2D<float4> tex, SamplerState state, uint flags,
                      UvGradient g) {
#ifdef SASHIKO_LEAF_SURFACE
    // Typed LeafCluster surfaces bind fixed textures only.
    return tex.SampleGrad(state, g.uv, g.dx, g.dy);
#else
    uint tag = flags & 31u;
    if (tag == 0u) return tex.SampleGrad(state, g.uv, g.dx, g.dy);
    uint2 dims;
    tex.GetDimensions(dims.x, dims.y);
    return tex.SampleLevel(state, vt_position(tex, dims, tag, 0u, g.uv, g.dx, g.dy) / float2(dims), 0.0);
#endif
}

#ifndef BISTRO_MATERIAL_SHADOW
#include "pbr_math.hlsli"
#include "surface.hlsli"
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) || defined(SASHIKO_GRAPH)
#include "direction_scale.hlsli"
#endif

struct MaterialSample { Surface surface; float output_alpha; };
struct MaterialFrame { float3 t; float3 b; float3 n; };

float3 material_direction(float3 v) {
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) || defined(SASHIKO_GRAPH)
    // Anisotropic transforms can produce tiny interpolated directions.
    return scale_extreme_direction(v);
#else
    return v;
#endif
}

float3 material_geometric_normal(float3 normal) {
    return unit_or(material_direction(normal), float3(0., 0., 1.));
}

MaterialFrame material_frame(float3 normal, float4 tangent, bool front) {
    float3 n = material_geometric_normal(normal);
    float3 t = material_direction(tangent.xyz);
    float3 axis = abs(n.z) < 0.9 ? float3(0.,0.,1.) : float3(0.,1.,0.);
    t = unit_or(t - n * dot(n,t), unit_or(cross(axis,n), float3(1.,0.,0.)));
    MaterialFrame f;
    f.t = front ? t : -t;
    f.n = front ? n : -n;
    f.b = cross(n,f.t) * (tangent.w < 0. ? -1. : 1.);
    return f;
}

float3 material_world(MaterialFrame frame, float3 n) {
    return unit_or(frame.t*n.x + frame.b*n.y + frame.n*n.z, frame.n);
}

// Normalize once when mapping to world space. Layer blending also needs
// a unit tangent-space vector before combining different normal textures.
float3 unpack_normal(float3 texel, float scale, uint encoding) {
    float3 n = texel * 2. - 1.;
    if (encoding != 0u) {
        if (encoding == 2u) n.y = -n.y;
        n.z = sqrt(saturate(1. - dot(n.xy,n.xy)));
    }
    return float3(n.xy*scale,n.z);
}
#endif
#endif
