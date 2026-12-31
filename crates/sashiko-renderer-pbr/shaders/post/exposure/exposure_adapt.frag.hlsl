Texture2D<float4> meter : register(t0,space0);
Texture2D<float4> history : register(t1,space0);
struct Adapt { float elapsed; uint flags; float protection_ev; float pre_ev; float4 limits; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Adapt> params : register(b7,space0);
float4 main(float4 position : SV_Position) : SV_Target0 {
    uint reset = params.flags & 3u;
    bool locked = (params.flags & 4u) != 0u;
    float3 reading = meter.Load(int3(0,0,0)).xyz;
    // Reserve only the requested top stops. A view filled with shade may
    // use all of them, while a sunlit opening limits the extra adaptation.
    float ceiling = params.limits.y;
    if (params.protection_ev > 0.)
        ceiling = clamp(reading.z + params.pre_ev, ceiling - params.protection_ev, ceiling);
    reading.x = clamp(reading.x + params.pre_ev, params.limits.x, ceiling);
    float4 prior = history.Load(int3(0, 0, 0));
    float previous = reset == 2 ? 0. : prior.x + prior.y;
    float ev = previous;
    if (reading.y > 0. && (!locked || reset != 0u)) {
        ev = reset != 0u ? reading.x : previous + clamp(reading.x-previous,-params.limits.z*params.elapsed,params.limits.w*params.elapsed);
    }
    // Preserve sub-half-ULP steps when the refresh rate is high.
    float coarse = round(ev * 32.) / 32.;
    return float4(coarse, ev - coarse, 0., 1.);
}
