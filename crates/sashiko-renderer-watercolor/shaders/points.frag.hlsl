// Specialize only the wash. The plain wash, vertex stages and post
// processing still use the original 256-byte view.
#define WATERCOLOR_POINTS 24
#include "surface.hlsli"

#ifdef DETAIL
#include "localShadow.hlsli"
#include "tone.hlsli"
#endif
float3 illuminate(float3 color, float3 pigment, float3 world, float3 normal,
                  bool receives, bool linearWash, out float3 reserved) {
    reserved=0;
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
            float3 contribution=view.points[2 * i + 1].rgb * (reach * reach * cosine);
#ifdef DETAIL
            if (linearWash && view.points[7].w<2) {
                contribution=view.points[2*i+1].rgb*(falloff(distance2,source.w)*cosine);
            }
            float4 last=view.points[47];
            if (receives && last.w<0 && cosine>0) {
                float4 selectLight=view.points[46].x==float(i+1) ? view.points[46] : last;
                [branch] if (selectLight.x==float(i+1)) {
                    float dist=sqrt(max(distance2,1e-16));
                    float loss=blockedLight(world,delta/dist,dist,selectLight.y,uint(-last.w));
                    contribution*=1-selectLight.z*loss;
                    // Transfer authority smoothly from the ambient proxy.
                    reserved+=contribution*saturate(selectLight.z*loss*2.5);
                }
            }
#endif
            incoming += contribution;
        }
    }
#ifdef WATERCOLOR_RECEIVER
    incoming *= receiverGain(world.xz);
#endif
#ifdef INSPECTION
    if (view.pixel.z == 1) return incoming;
#endif
#ifdef DETAIL
    if (linearWash) return incoming;
#endif
    // Lift a pigment towards the light before concentration and paper.
    // The response has a soft shoulder, including where sources overlap.
    float3 lift = 1.0 - exp2(-incoming * (0.34 + 0.66 * pigment));
#ifdef DETAIL
    reserved=(1.0-color)*lift*reserved/max(incoming,1e-6);
#endif
    return color + (1.0 - color) * lift;
}

#include "wash.frag.hlsl"
