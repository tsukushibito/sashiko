// Composite at the receiving mesh only. The normal wash still defines
// density, control channels and both components of the contour offset.
#include "plane.hlsli"
float distanceFromCenter(float2 p) {
    float2 q = abs(p - plane.center.xz) / plane.shape.xy;
    return plane.shape.w > 0.5 ? length(q) : max(q.x, q.y);
}
float receiverGain(float2 p) {
    return distanceFromCenter(p) > 1.0 ? 1.0 : plane.tint.w;
}

#define WATERCOLOR_RECEIVER
#define main originalWash
#include "points.frag.hlsl"
#undef main

Texture2D<float4> reflected : register(t6);
SamplerState mirrorClamp : register(s8);

float2 slopeAt(float2 p) {
    float2 gradient = 0;
    uint waves = min(uint(plane.motion.z), 8u);
    [loop] for (uint i = 0; i < waves; ++i) {
        float4 w = plane.waves[i];
        gradient += w.xy * (w.w * cos(dot(p, w.xy) + w.z));
    }
    uint count = min(uint(plane.motion.w), 48u);
    [loop] for (uint j = 0; j < count; ++j) {
        float4 ring = plane.rings[2u * j];
        float2 v = p - ring.xy;
        float r = length(v);
        float d = (r - ring.z) * ring.w;
        // Derivative of a compact, smooth crest. The radial direction
        // and its slope fade continuously at the centre.
        float k = saturate(1.0 - d * d);
        float a = plane.rings[2u * j + 1u].x * (-3.5 * clamp(d, -1., 1.) * k * k);
        gradient += v * (a / max(1e-5, r));
    }
    return gradient;
}

float4 readReflection(float2 uv) {
    return reflected.SampleLevel(mirrorClamp, uv, 0);
}

// Transparent black behind the geometry. Keep the filtered RGB
// premultiplied so a soft edge blends into the underlying wash.
float4 ink(float2 uv, float2 pixel) {
    float2 u = float2(min(0.021, pixel.x * plane.filter.z), 0);
    float4 c = readReflection(uv) * 0.34;
    c += (readReflection(uv - u * 0.46) + readReflection(uv + u * 0.46)) * 0.23;
    c += (readReflection(uv - u) + readReflection(uv + u)) * 0.1;
    float reach = min(0.075, pixel.y * plane.filter.w);
    if (reach > 0) {
        // Retain the core and pull only luminous pigment vertically.
        float2 stepY = float2(0, reach / 12.0);
        float4 light = 0;
        [loop] for (int i = -12; i <= 12; ++i) {
            float4 sampleInk = readReflection(uv + stepY * i);
            float peak = max(sampleInk.r, max(sampleInk.g, sampleInk.b));
            float bright = smoothstep(0.327, 0.522, max(luminance(sampleInk.rgb), 0.89 * peak));
            light += sampleInk * (bright * (15.0 - abs(float(i))) / 219.0);
        }
        // Lift the illuminated streak without clipping highlights. Ease
        // out the lift as the vertical spread approaches zero, including
        // the sheltered strip at the perimeter.
        float amount = smoothstep(0.0, 0.022, reach);
        float peakLight = max(light.r, max(light.g, light.b));
        float gain = amount * (1.0 - pow(saturate(1.0 - peakLight), 3.2));
        c.rgb += max(0.0, light.rgb / max(peakLight, 1e-5) - c.rgb) * gain;
        c.a += (1.0 - c.a) * gain;
    }
    return c;
}

Wash main(Brush input) {
    Wash result = originalWash(input);
    float2 p = input.position.xz;
    float radius = distanceFromCenter(p);
    if (radius > 1.0) return result;
    float inside = (1.0 - radius) * min(plane.shape.x, plane.shape.y);
    float bank = smoothstep(0.0, plane.shape.z, inside);

    float2 slope = slopeAt(p);
    float4 world = float4(input.position, 1.0);
    float4 clip = view.c0 * world.x + view.c1 * world.y + view.c2 * world.z + view.c3;
    // Project a horizontal displacement into the screen tangent basis.
    // Distant strokes contract in perspective. Orthographic translation
    // has no effect on their size or direction.
    float2 delta = (view.c0.xy * slope.x + view.c2.xy * slope.y) / max(clip.w, 1e-5);
    delta *= plane.motion.xy * bank;
    delta *= rsqrt(1.0 + dot(delta, delta) * 900.0);
    float2 pixel = view.pixel.xy * plane.center.w;
    float2 uv = (input.clip.xy * view.pixel.xy - 0.5) * plane.center.w + 0.5;
    // A vertical streak can be longer than a horizontal brush stroke.
    // Ease toward zero displacement at the limit of the guard band.
    float reach = min(0.075, pixel.y * plane.filter.w);
    delta.y *= min(1.0, 30.0 * (0.5 * (1.0 - plane.center.w) - reach));
    float4 impression = ink(uv + delta, pixel * bank);

    float facing = abs(unitVector(toEye(input.position)).y);
    float weight = lerp(plane.filter.y, plane.filter.x, facing * facing);
    float3 base = result.color.rgb;
    result.color.rgb = base * (1 - weight * impression.a) + weight * impression.rgb * plane.tint.rgb;
    float mode=-view.points[41].w;
    if (mode>=2 && mode<4 && view.points[29].w!=0 && view.points[3].w!=0 && view.pixel.z!=1) {
        uint bits=asuint(mode);
        float wave,feather;
        float outer=washEdge(input.clip.xy,paperSpread(bits),wave,feather);
        float opening=dryingFront(input.clip.xy,outer,wave,feather);
        float3 glaze=thinPigment(result.color.rgb,bits,opening,false);
        result.color.rgb=lerp(result.color.rgb,glaze,paperDarkness(bits));
    }
    return result;
}
