#include "view.hlsli"

// Two separable filters sharing full-resolution depth. The horizontal pass
// reads wash + control. The vertical pass reads both horizontal results.
Texture2D<float4> first : register(t1);
Texture2D<float4> second : register(t2);
Texture2D<float> depth : register(t3);
SamplerState nearest : register(s4);

struct Layer {
    float3 pigment;
    float3 edge;
    float z;
    float donorZ;
    float wet;
};

Layer fetchLayer(float2 uv) {
    float4 a = first.SampleLevel(nearest, uv, 0);
    float4 b = second.SampleLevel(nearest, uv, 0);
    float z = min(65504, eyeDepth(depth.SampleLevel(nearest, uv, 0)));
#ifdef HORIZONTAL
    Layer result = {a.rgb, a.rgb, z, z, b.b};
#else
    Layer result = {b.rgb, a.rgb, z, a.a, b.a};
#endif
    return result;
}

struct Filter {
    float4 gaussian : SV_Target0; // small blur, depth of nearest wet contributor
    float4 bleed : SV_Target1;    // wide diffusion, propagated wetness
};

Filter main(float4 position : SV_Position) {
    float2 uv = position.xy * view.textureInfo.yz;
#ifdef HORIZONTAL
    float2 stepUV = float2(view.textureInfo.y, 0);
#else
    float2 stepUV = float2(0, view.textureInfo.z);
#endif
    Layer source = fetchLayer(uv);
    float wet = source.wet;
    float front = wet > 0 ? source.donorZ : 65504;
    float3 blur = 0;
    float3 color = 0;
    float sum = 0;
    // A rejected sample contributes the original color, never an empty
    // pixel. Diffusion crosses a silhouette only when the nearer layer is wet.
    [unroll] for (int i = -10; i <= 10; ++i) {
        Layer tap = fetchLayer(uv + float(i) * stepUV);
        if (abs(i) <= 2) {
            float small = i == 0 ? 0.402620 : (abs(i) == 1 ? 0.244201 : 0.054489);
            blur += small * tap.edge;
        }
        float weight = exp(-0.5 * float(i * i) / (4.8 * 4.8));
        bool closer = tap.z < source.z - view.range.w;
        float allowed = closer ? tap.wet : source.wet;
        if (allowed > 0) {
            wet = max(wet, allowed * weight);
            if (tap.wet > 0) front = min(front, tap.donorZ);
        }
        color += weight * (allowed > 0 ? tap.pigment : source.pigment);
        sum += weight;
    }
    Filter filtered = {float4(blur, front), float4(color / sum, wet)};
    return filtered;
}
