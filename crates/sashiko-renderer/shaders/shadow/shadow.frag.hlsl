#define BISTRO_MATERIAL_SHADOW
#ifndef RENDERER_MATERIAL_INCLUDE
#define RENDERER_MATERIAL_INCLUDE "material_sampling.hlsli"
#endif
#include RENDERER_MATERIAL_INCLUDE
#ifdef RENDERER_CAMERA_DEPTH
#include "lod.hlsli"
#endif

#ifdef SASHIKO_VISIBILITY
uint2 main(
#else
void main(
#endif
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(0) float2 texcoord : TEXCOORD0,
#endif
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_NO_PARITY)
    BISTRO_LOCATION(1) nointerpolation uint mirrored : TEXCOORD1,
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(2) float2 uv1 : TEXCOORD2,
#endif
#ifdef RENDERER_CAMERA_DEPTH
    float4 pixel : SV_Position,
#endif
#ifdef SASHIKO_VISIBILITY
    BISTRO_LOCATION(3) nointerpolation uint draw_id : TEXCOORD3,
    uint primitive : SV_PrimitiveID,
#endif
    bool front_facing : SV_IsFrontFace
)
#ifdef SASHIKO_VISIBILITY
    : SV_Target0
#endif
{
#ifdef RENDERER_CAMERA_DEPTH
    front_facing = front_facing != ((mirrored & 1u) != 0u);
#elif defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_NO_PARITY)
    front_facing = front_facing != (mirrored != 0u);
#endif
#ifdef SASHIKO_GRAPH
#ifdef SASHIKO_NO_UV0
    UvGradient primary = (UvGradient)0;
#else
    UvGradient primary = material_uv_gradient(texcoord);
#endif
#ifdef SASHIKO_UV1
    UvGradient secondary = material_uv_gradient(uv1);
#else
    UvGradient secondary = primary;
#endif
    graph_coverage(primary,secondary,front_facing);
#else
    sample_shadow_material(texcoord, front_facing);
#endif
#ifdef RENDERER_CAMERA_DEPTH
#ifdef SASHIKO_GRAPH
    apply_lod_coverage(mirrored, pixel.xy);
#else
    // The meadow carries water and droplet identity above the coverage bits.
    apply_lod_coverage(mirrored & 1023u, pixel.xy);
#endif
#endif
#ifdef SASHIKO_VISIBILITY
    // A u32 index count describes fewer than 2^31 triangle-list primitives.
    return uint2(draw_id, primitive | (front_facing ? 0u : 0x80000000u));
#endif
}
