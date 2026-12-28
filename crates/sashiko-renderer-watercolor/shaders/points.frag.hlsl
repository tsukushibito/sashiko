// Specialize only the wash. The plain wash, vertex stages and post
// processing still use the original 256-byte view.
#define WATERCOLOR_POINTS 24
#include "surface.hlsli"

float3 illuminate(float3 color, float3 pigment, float3 world, float3 normal) {
    float3 incoming = 0.0;
    uint count = min(uint(view.points[1].w), uint(WATERCOLOR_POINTS));
    [loop] for (uint i = 0; i < count; ++i) {
        float4 source = view.points[2 * i];
        float3 delta = source.xyz - world;
        float distance2 = dot(delta, delta);
        float reach = 1.0 - distance2 * source.w;
        if (reach > 0.0) {
            float cosine = saturate(dot(delta, normal) * rsqrt(max(distance2, 1e-16)));
            // Zero slope at the outer boundary. No back-side contribution.
            incoming += view.points[2 * i + 1].rgb * (reach * reach * cosine);
        }
    }
#ifdef WATERCOLOR_RECEIVER
    incoming *= receiverGain(world.xz);
#endif
    // Lift a pigment towards the light before concentration and paper.
    // The response has a soft shoulder, including where sources overlap.
    float3 lift = 1.0 - exp2(-incoming * (0.34 + 0.66 * pigment));
    return color + (1.0 - color) * lift;
}

#include "wash.frag.hlsl"
