// Keep TEXCOORD0 in DXIL interpolator 1 to match the vertex signature.
float4 main(float4 position : SV_Position, float4 info : TEXCOORD0
#ifdef WATER_SHORE
    ,float2 stage : TEXCOORD1
#elif defined(WATER_MOTION)
    ,float4 prior : TEXCOORD1
#endif
    ) : SV_Target0 {
#ifdef WATER_MOTION
    clip(info.x-0.00001);
    float2 delta = prior.xy/max(0.0001,prior.w)-position.xy;
    bool reuse = info.y>=0.00001 && prior.w>0. && prior.z>=0. && prior.z<=prior.w
                 && all(abs(delta)<65504.);
    return float4(reuse ? delta:float2(0.,0.),reuse ? min(65504.,prior.w):0.,
                  min(65504.,info.z));
#elif !defined(WATER_SHORE)
    // Clip the actual linear intersection, including partially filled faces.
    // Never turn a dry lip into a receiver or a solid shadow caster.
    clip(info.z-0.00001);
    return clamp(info,-65504.,65504.);
#else
    float active = step(0.00001,info.x);
    float history = step(0.,info.y)*saturate(info.z);
    clip(max(active,history)-0.00001);
    // Relative levels keep half precision at the bank. Coverage is separate
    // for the moving contact and the older, drying high-water mark.
    return float4(stage.x*active,active,stage.y*history,history);
#endif
}
