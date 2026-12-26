#include "view.hlsli"

Texture2D<float4> wash : register(t1);
Texture2D<float4> control : register(t2);
Texture2D<float> depth : register(t3);
SamplerState nearest : register(s4);

struct Block {
    float4 edge : SV_Target0;
    float4 paint : SV_Target1;
};

Block main(float4 position : SV_Position) {
    float2 block = floor(position.xy);
    float4 z;
    uint front = 0;
    [unroll] for (uint i = 0; i < 4; ++i) {
        z[i] = eyeDepth(depth.SampleLevel(nearest, laneUV(block, i), 0));
        if (z[i] < z[front]) front = i;
    }

    // Edge detection sees all four samples. Reduce pigment and wetness only
    // on the nearest layer so a thin foreground stroke survives either phase.
    float3 average = 0;
    float4 pigment = 0;
    float count = 0;
    [unroll] for (uint j = 0; j < 4; ++j) {
        float2 uv = laneUV(block, j);
        float3 color = wash.SampleLevel(nearest, uv, 0).rgb;
        float wet = control.SampleLevel(nearest, uv, 0).b;
        float same = z[j] <= z[front] + view.range.w ? 1.0 : 0.0;
        average += color;
        pigment += same * float4(color, wet);
        count += same;
    }
    pigment /= count;
    Block result = {float4(pigment.rgb, luminance(average * 0.25)),
                    float4(pigment.rgb, blockInfo(front, pigment.a))};
    return result;
}
