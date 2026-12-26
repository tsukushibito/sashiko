#include "view.hlsli"

// Both axes keep the representative lane and local wetness fixed. Recover
// depth from D32 each time, never from a rounded eye-space depth.
Texture2D<float4> first : register(t1);
Texture2D<float4> second : register(t2);
Texture2D<float> depth : register(t3);
SamplerState nearest : register(s4);

struct Layer {
    float3 dry;
    float3 soaked;
    float edge;
    float z;
    float info;
};

Layer fetchLayer(float2 block) {
    block = clampBlock(block);
    float2 uv = (block + 0.5) * view.textureInfo.yz;
    float4 a = first.SampleLevel(nearest, uv, 0);
    float4 b = second.SampleLevel(nearest, uv, 0);
    float z = eyeDepth(depth.SampleLevel(nearest, laneUV(block, blockLane(b.a)), 0));
    Layer result = {a.rgb, b.rgb, a.a, z, b.a};
    return result;
}

struct Filter {
    float4 gaussian : SV_Target0; // dry receiver, blurred luminance
    float4 bleed : SV_Target1;    // soaked receiver, representative lane and wetness
};

Filter main(float4 position : SV_Position) {
    float2 block = floor(position.xy);
#ifdef HORIZONTAL
    float2 axis = float2(1, 0);
#else
    float2 axis = float2(0, 1);
#endif
    Layer source = fetchLayer(block);
    float blur = 0;
    float3 dry = 0;
    float3 soaked = 0;
    float sum = 0;
    // Accumulate only the change, so zero gain and flat fields are exact.
    [unroll] for (int i = -10; i <= 10; ++i) {
        Layer tap = fetchLayer(block + float(i) * axis);
        if (abs(i) <= 2) {
            float small = i == 0 ? 0.402620 : (abs(i) == 1 ? 0.244201 : 0.054489);
            blur += small * tap.edge;
        }
        float weight = exp(-0.5 * float(i * i) / (4.8 * 4.8));
        // A nearer stroke can deposit pigment even on dry paper. Compute
        // both endpoints so a neighbouring wet texel cannot wet a dry one
        // when the full-resolution control is restored in the paper pass.
        bool nearer = tap.z < source.z - view.range.w;
        float donor = blockWet(tap.info);
        float3 ink = lerp(tap.dry, tap.soaked, donor);
        dry += weight * (nearer ? donor : 0.0) * (ink - source.dry);
        soaked += weight * (nearer ? donor : 1.0) *
                  ((nearer ? ink : tap.soaked) - source.soaked);
        sum += weight;
    }
    Filter filtered = {float4(source.dry + dry / sum, blur),
                       float4(source.soaked + soaked / sum, source.info)};
    return filtered;
}
