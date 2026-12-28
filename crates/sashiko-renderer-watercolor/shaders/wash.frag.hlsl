#ifndef WATERCOLOR_POINTS
#include "surface.hlsli"
#endif

Texture2D<float> shadowMap : register(t3);
SamplerState pointClamp : register(s4);

float castShadow(float3 world, float lightCosine) {
    if (view.sun.w <= 0) return 0;
    float4 p = float4(world, 1.0);
    float3 q = float3(dot(view.lightX, p), dot(view.lightY, p), dot(view.lightZ, p));
    float2 uv = 0.5 * q.xy + 0.5;
    float inside = saturate((1 - max(abs(q.x), abs(q.y))) * 20);
    if (inside == 0 || q.z < 0 || q.z > 1) return 0;
    float texel = view.textureInfo.w;
    float bias = texel * (1.2 + 2.8 * (1 - saturate(lightCosine)));
    float blocked = 0.0;
    // A tent filter keeps the cast shadow soft and deterministic.
    [unroll] for (int j = -2; j <= 2; ++j) {
        [unroll] for (int i = -2; i <= 2; ++i) {
            float z = shadowMap.SampleLevel(pointClamp, uv + float2(i,j) * texel, 0);
            blocked += (z + bias < q.z) ? float((3 - abs(i)) * (3 - abs(j))) : 0.0;
        }
    }
    return saturate(inside * view.sun.w * blocked / 81.0);
}

struct Wash {
    float4 color : SV_Target0;
    float4 mask : SV_Target1;
};

Wash main(Brush input) {
    float4 mask = controls.SampleLevel(repeatUV, input.uv, 0);
    float wet = wetness(mask.b);
    float3 n = unitVector(input.normal);
    if (dot(n, toEye(input.position)) < 0) n = -n;
    float cosine = dot(view.sun.xyz, n);
    float shade = castShadow(input.position, cosine);
    float diffuse = smoothstep(-0.45, 0.93, cosine) * (1 - 0.84 * shade);
    float3 pigment = saturate(paint.pigment.rgb);

    // Object-space concentration, stretched along the brush UVs. Do not
    // reseed on a camera move or when the skin palette changes.
    float2 uv = input.uv;
    float eddy = grain(uv * 6.0 + 3.7);
    float wash = 0.65 * eddy + 0.38 * grain(turn(uv) * 14.0 + eddy) +
                 0.17 * grain(uv * float2(55.0, 17.0) + eddy * 2.4);
    float variation = wash * view.paper.w * paint.n0.w;
    float strength = max(0.0, paint.pigment.w * (mask.a * (255.0 / 128.0)) * (1 + variation));

    // Add the luminous hue in the user-selected portion of the lit
    // hemisphere (cangiante), then dilute that pigment toward the paper.
    float area = max(1e-5, paint.controls.w);
    float da = saturate((cosine - 1 + area + 0.24 * area * variation) / area) * (1 - shade);
    float3 lit = saturate(pigment + da * paint.controls.y * view.light.w * view.light.rgb);
    float3 diluted = lerp(lit, 1.0, saturate(paint.controls.x * view.shade.w * da));

    // An underpainting of cool pigment unifies self-shadow and cast shadows.
    // Its strength is separate from the directional pigment and the paper.
    float light = saturate(diffuse + 0.10 * variation);
    float3 cool = lerp(diluted * view.shade.rgb, view.shade.rgb, 0.22);
    float3 color = lerp(cool, diluted, 0.20 + 0.80 * light);
#ifdef WATERCOLOR_POINTS
    color = illuminate(color, pigment, input.position, n);
#endif
    float3 reflection = view.paper.rgb * pow(max(0.0001, color), strength);
    float distortion = paint.n1.w * mask.r;
    float granulation = paint.n2.w * mask.g;
    // Store the two components in spare alpha channels. The y displacement
    // is bounded by 1.95 px before applying the local and camera gains.
    // Shadow inspection consumes no displacement and reuses the x channel.
    float2 tremor = input.tremor * (mask.r * (255.0 / 128.0));
    float x = view.pixel.z == 7 ? shade : tremor.x;
    float y = (128.0 + 32.0 * tremor.y) / 255.0;
    Wash result = {float4(reflection, x), float4(distortion, granulation, wet, y)};
    return result;
}
