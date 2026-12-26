Texture2D<float4> meter : register(t0,space0);
Texture2D<float4> history : register(t1,space0);
struct Adapt { float elapsed; uint reset; uint locked; float pre_ev; float4 limits; };
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Adapt> params : register(b7,space0);
float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 reading = meter.Load(int3(0,0,0)).xy;
    reading.x = clamp(reading.x + params.pre_ev, params.limits.x, params.limits.y);
    float4 prior = history.Load(int3(0, 0, 0));
    float previous = params.reset == 2 ? 0. : prior.x + prior.y;
    float ev = previous;
    if (reading.y > 0. && (!params.locked || params.reset)) {
        ev = params.reset ? reading.x : previous + clamp(reading.x-previous,-params.limits.z*params.elapsed,params.limits.w*params.elapsed);
    }
    // Preserve sub-half-ULP steps when the refresh rate is high.
    float coarse = round(ev * 32.) / 32.;
    return float4(coarse, ev - coarse, 0., 1.);
}
