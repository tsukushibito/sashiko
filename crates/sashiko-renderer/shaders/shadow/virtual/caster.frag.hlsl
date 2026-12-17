#include "virtual_shadow_math.hlsli"
#define BISTRO_MATERIAL_SHADOW
#include "material_sampling.hlsli"

void main(
#ifndef SASHIKO_NO_UV0
          BISTRO_LOCATION(0) float2 uv : TEXCOORD0,
#endif
          BISTRO_LOCATION(1) nointerpolation uint tile : TEXCOORD1,
#ifndef SASHIKO_NO_PARITY
          BISTRO_LOCATION(2) nointerpolation uint mirrored : TEXCOORD2,
#endif
#ifdef SASHIKO_UV1
          BISTRO_LOCATION(3) float2 uv1 : TEXCOORD3,
#endif
          float4 pixel : SV_Position, bool front_facing : SV_IsFrontFace) {
    // Our positive light Y maps down the atlas, opposite the CSM projection.
#ifdef SASHIKO_GRAPH
#ifdef SASHIKO_NO_UV0
    float2 uv = 0.;
#endif
#ifndef SASHIKO_UV1
    float2 uv1 = 0.;
#endif
#ifndef SASHIKO_NO_PARITY
    front_facing = !front_facing != (mirrored != 0);
#endif
    graph_mask(uv, uv1, front_facing);
#else
    sample_shadow_material(uv, !front_facing != (mirrored != 0));
#endif
    if (any(uint2(pixel.xy) - virtual_tile_origin(tile) >= VSM_TILE)) discard;
}
