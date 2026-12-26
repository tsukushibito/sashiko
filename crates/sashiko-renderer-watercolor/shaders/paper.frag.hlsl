#include "view.hlsli"
#include "noise.hlsli"

Texture2D<float4> wash : register(t1);
Texture2D<float4> control : register(t2);
Texture2D<float> depth : register(t3);
Texture2D<float4> gaussian : register(t4);
Texture2D<float4> bleed : register(t5);
SamplerState smoothClamp : register(s6);
SamplerState pointClamp : register(s7);

// The relief is fixed to the drawing surface, in display pixels. The small
// elongated grains sit on a lower-frequency uneven bed of pressed fibres.
float3 surface(float2 p) {
    float2 q = p / view.pixel.w;
    float cloud = grain(turn(q) * 0.031);
    float2 tilt = float2(grain(q * 0.29), grain(turn(q) * 0.32 + 8.2));
    float2 warp = float2(grain(q * 0.071), grain(q * 0.104 + 5.8));
    float lint = grain(turn(q) * float2(0.45, 1.2) + tilt);
    float height = 0.45 * cloud + 0.53 * (tilt.x + tilt.y) + 0.68 * lint;
    return float3(tilt * 0.9 + warp * 1.65, height);
}

// Recheck each contributing half-size texel at the original, full-size
// destination depth. A bilinear color lookup alone can cross a dry contour.
float3 diffuse(float2 uv, float3 color, float wet, float z) {
    float2 loc = uv / view.textureInfo.yz - 0.5;
    float2 weight = frac(loc);
    float2 origin = floor(loc) + 0.5;
    float3 delta = 0;
    [unroll] for (int y = 0; y <= 1; ++y) {
        [unroll] for (int x = 0; x <= 1; ++x) {
            float2 p = (origin + float2(x,y)) * view.textureInfo.yz;
            float4 b = bleed.SampleLevel(pointClamp, p, 0);
            float front = gaussian.SampleLevel(pointClamp, p, 0).a;
            float w = (x == 0 ? 1-weight.x : weight.x) * (y == 0 ? 1-weight.y : weight.y);
            if (wet > 0 || front < z - view.range.w)
                delta += w * (b.rgb - color) * saturate(b.a * view.effects.x);
        }
    }
    return color + delta;
}

float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 uv = position.xy * view.pixel.xy;
    float3 paper = surface(position.xy);
    float4 mask = control.SampleLevel(pointClamp, uv, 0);
    float4 raw = wash.SampleLevel(smoothClamp, uv, 0);
    float z = eyeDepth(depth.SampleLevel(pointClamp, uv, 0));
    float mode = view.pixel.z;
    if (mode == 1) return float4(raw.rgb, 1);
    if (mode == 2) return float4(mask.rgb, 1);
    if (mode == 3) return float4((z / max(view.range.y, 1e-20)).xxx, 1);
    if (mode == 6) return float4(saturate(0.5 + 0.45 * paper), 1);
    if (mode == 7) return float4((1 - raw.a).xxx, 1);

    float2 offset = paper.xy * mask.r * view.effects.z * 3.4 * view.pixel.xy;
    float2 pos = uv + offset;
    float4 paint = wash.SampleLevel(smoothClamp, pos, 0);
    float4 local = control.SampleLevel(pointClamp, pos, 0);
    float d = eyeDepth(depth.SampleLevel(pointClamp, pos, 0));
    float3 color = diffuse(pos, paint.rgb, local.b, d);
    if (mode == 4) return float4(color, 1);

    // Pigment accumulates on the darker side of a transition. Suppress
    // gradual gradients and weaken the tide line in wet-in-wet areas.
    float3 blur = gaussian.SampleLevel(smoothClamp, pos, 0).rgb;
    float edge = smoothstep(0.015, 0.27, dot(blur - paint.rgb, float3(0.25, 0.62, 0.13)));
    edge *= 1.0 - local.b;
    if (mode == 5) return float4(edge.xxx, 1);

    float concentration = 1.0 + edge * view.effects.y * 0.77;
    concentration -= paper.z * view.effects.w * local.g * 0.73;
    // Preserve the original wash exactly when there is no concentration
    // change. A round trip through log2/exp2 can move a half-float by one ULP.
    if (concentration != 1.0) {
        float3 substrate = view.paper.rgb;
        float3 transmission = saturate(color / max(substrate, 1e-5));
        color = substrate * pow(transmission, max(0.12, concentration));
    }
    float relief = 1 + (0.036 * paper.z + 0.014 * paper.x) * view.textureInfo.x;
    return float4(saturate(color * relief), 1);
}
