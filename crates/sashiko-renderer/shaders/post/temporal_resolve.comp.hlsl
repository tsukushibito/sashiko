// Scene-linear HDR, top-left origin. All history is on the stable output grid.
Texture2D<float4> scene : register(t0, space0); // alpha: pre-exposure ratio
Texture2D<float4> motion_depth : register(t1, space0); // prev - now, predicted Z, current Z
Texture2D<float4> history : register(t2, space0); // alpha: linear Z
Texture2D<float4> statistics : register(t3, space0);
Texture2D<float4> reactive : register(t4, space0);
cbuffer Projection : register(b5, space0) {
    float2 jitter;
    float2 jitter_delta;
    float has_history;
    float has_reactive;
    float2 reserved;
};
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> result : register(u0, space1);
#ifdef __spirv__
[[vk::image_format("rgba8")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<unorm float4> next_statistics : register(u1, space1);

int2 size_of(Texture2D<float4> image) {
    uint w, h, mips;
    image.GetDimensions(0, w, h, mips);
    return int2(w, h);
}

float luma(float3 c) {
    return dot(c, float3(0.25, 0.5, 0.25));
}

struct Footprint {
    float3 color;
    float3 low;
    float3 high;
    float3 mean;
    float3 sigma;
    float4 motion;
    float far_z;
    float span;
    float divergence;
    float exposure;
};

// A three-tap quadratic filter reproduces a linear ramp at its exact
// unjittered position. Limit its negative lobe on high contrast edges.
float2 quadratic(int2 offset, float2 phase) {
    float2 i = float2(offset);
    return (1. - abs(i)) * (1. - phase * phase) + 0.5 * i * phase * (1. + i * phase);
}

Footprint gather_scene(int2 p) {
    int2 end = size_of(scene) - 1;
    int2 mv_end = size_of(motion_depth) - 1;
    float4 centre = scene.Load(int3(min(p, end), 0));
    float4 mv = motion_depth.Load(int3(min(p, mv_end), 0));
    Footprint s;
    s.low = s.high = centre.rgb;
    s.motion = mv;
    s.far_z = mv.w;
    s.exposure = centre.a;
    float3 sum = 0, squares = 0, smooth_color = 0, sharp = 0;
    float divergence = 0;
    [unroll] for (int y = -1; y <= 1; ++y) {
        [unroll] for (int x = -1; x <= 1; ++x) {
            int2 offset = int2(x, y);
            int2 q = p + offset;
            float3 c = scene.Load(int3(clamp(q, 0, end), 0)).rgb;
            float2 w = saturate(1. - abs(float2(offset) - jitter));
            float3 delta = c - centre.rgb;
            smooth_color += delta * (w.x * w.y);
            float2 k = quadratic(offset, jitter);
            sharp += delta * (k.x * k.y);
            sum += c;
            squares += c * c;
            s.low = min(s.low, c);
            s.high = max(s.high, c);
            // A foreground tap owns its velocity *and* both depths. Never
            // manufacture correspondence for a cut or a newly spawned object.
            if (mv.z > 0. && mv.w > 0. && any(jitter != 0.)) {
                float4 tap = motion_depth.Load(int3(clamp(q, 0, mv_end), 0));
                if (tap.w > 0. && tap.w < s.motion.w) s.motion = tap;
                s.far_z = max(s.far_z, tap.w);
                float2 diff = mv.xy - tap.xy;
                divergence = max(divergence, dot(diff, diff));
            }
        }
    }
    s.color = lerp(centre.rgb + smooth_color, clamp(centre.rgb + sharp, s.low, s.high), 0.875);
    s.mean = sum / 9.;
    s.sigma = sqrt(max(0., squares / 9. - s.mean * s.mean));
    s.span = saturate(1. - s.motion.w / max(s.far_z, 1.e-5));
    s.divergence = smoothstep(0.04, 2.25, divergence);
    return s;
}

struct Prior {
    float3 color;
    float confidence;
    float4 data;
};

float correspondence(float prior_z, float span, float z, float upper, float tolerance, float divergence) {
    if (prior_z <= 0.) return 0.;
    if (abs(prior_z - z) <= tolerance) return 1.;
    bool intersects = prior_z <= upper + tolerance && (z - tolerance) * (1. - span) <= prior_z;
    return intersects ? 1. - divergence : 0.;
}

// Coherent parallax on a sloped or finely perforated surface can expose
// a different nearest sample on every phase. Test the two depth intervals,
// retaining strict separation where adjacent velocities disagree.
Prior reproject(Footprint s, float2 pos) {
    int2 last = size_of(history) - 1;
    int2 stat_end = size_of(statistics) - 1;
    Prior h = (Prior)0;
    if (has_history == 0. || !(s.motion.z > 0. && s.motion.w > 0.) ||
        !all(pos >= 0.) || !all(pos <= float2(last))) return h;
    int2 base = clamp(int2(floor(pos)), 0, last);
    float2 f = frac(pos);
    float z = s.motion.z;
    float tolerance = max(0.01, z * 0.01);
    float upper = z / max(1. - s.span, 1.e-5);
    if (all(f == 0.)) {
        float4 tap = history.Load(int3(base, 0));
        float4 stats = statistics.Load(int3(min(base, stat_end), 0));
        h.confidence = correspondence(tap.a, stats.w, z, upper, tolerance, s.divergence);
        h.color = tap.rgb * s.exposure;
        h.data = stats;
        return h;
    }
    float3 sum = 0;
    float4 data = 0;
    float3 core = 0;
    float3 low = 65504., high = 0.;
    // Correct the low-pass response of a bilinear history sample with
    // a centred second difference per axis. These cubic weights preserve
    // both constants and linear ramps, including diagonal motion.
    float2 correction = 0.76 * f * (1. - f);
    float total = 0;
    [unroll] for (int y = 0; y <= 1; ++y) {
        [unroll] for (int x = 0; x <= 1; ++x) {
            int2 q = min(base + int2(x, y), last);
            float4 tap = history.Load(int3(q, 0));
            float4 stats = statistics.Load(int3(min(q, stat_end), 0));
            float valid = correspondence(tap.a, stats.w, z, upper, tolerance, s.divergence);
            float w = (x ? f.x : 1. - f.x) * (y ? f.y : 1. - f.y);
            w *= valid;
            float2 filter = float2(x ? f.x : 1. - f.x, y ? f.y : 1. - f.y);
            core += tap.rgb * dot(correction, (1. - filter) * filter.yx);
            low = min(low, tap.rgb);
            high = max(high, tap.rgb);
            sum += tap.rgb * w;
            data += stats * w;
            total += w;
        }
    }
    bool interior = (f.x == 0. || (base.x >= 1 && base.x + 2 <= last.x))
        && (f.y == 0. || (base.y >= 1 && base.y + 2 <= last.y));
    if (total > 0.999 && interior && any(correction > 0.001)) {
        float3 edge = 0.;
        float2 depth_error = 0.;
        [unroll] for (int k = 0; k <= 1; ++k) {
            float4 left = history.Load(int3(clamp(base + int2(-1,k), 0, last), 0));
            float4 right = history.Load(int3(min(base + int2(2,k), last), 0));
            float4 up = history.Load(int3(clamp(base + int2(k,-1), 0, last), 0));
            float4 down = history.Load(int3(min(base + int2(k,2), last), 0));
            float2 w = k ? f : 1. - f;
            edge += correction.x * lerp(left.rgb, right.rgb, f.x) * w.y
                  + correction.y * lerp(up.rgb, down.rgb, f.y) * w.x;
            depth_error = max(depth_error, w.yx * max(abs(float2(left.a,up.a)-z), abs(float2(right.a,down.a)-z)));
        }
        // Never overshoot the central footprint, even at an emissive edge.
        if ((f.x == 0. || depth_error.x <= tolerance + upper - z) &&
            (f.y == 0. || depth_error.y <= tolerance + upper - z)) {
            float gain = 1. + 2. * (correction.x + correction.y);
            sum = clamp(sum * gain - core - edge, low, high) * total;
        }
    }
    h.confidence = total;
    h.color = sum * (s.exposure / max(total, 1.e-5));
    h.data = data / max(total, 1.e-5);
    return h;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint w, h, sw, sh;
    result.GetDimensions(w, h);
    next_statistics.GetDimensions(sw, sh);
    if (id.x >= min(w, sw) || id.y >= min(h, sh)) return;
    int2 p = int2(id.xy);
    Footprint s = gather_scene(p);
    float2 displacement = s.motion.xy - jitter_delta;
    // Suppress round-off in world position reconstruction at rest.
    if (dot(displacement, displacement) < 0.000064) displacement = 0.;
    Prior prior = reproject(s, float2(p) + displacement);
    float mask = 0.;
    if (has_reactive != 0.) {
        mask = saturate(reactive.Load(int3(min(p, size_of(reactive) - 1), 0)).r);
    }
    float confidence = prior.confidence * (1. - mask);
    float3 color = s.color;
    float count = 1.;
    float residual = 0., flicker = 0.;
    if (confidence > 0.) {
        float3 old = prior.color;
        float speed = smoothstep(0., 12., length(displacement));
        // Recurring changes of sign indicate alternating coverage. Remember
        // that locally, but release it at moving silhouettes and shading cuts.
        float now = luma(color), then = luma(old);
        residual = (now - then) / (now + then + 1.e-4);
        float last = (prior.data.y * 255. - 128.) / 127.;
        float reversal = smoothstep(0.002, 0.03, -last * residual);
        flicker = max(0.88 * prior.data.z, reversal) * confidence * (1. - s.divergence);
        float3 radius = s.sigma * lerp(2.25, 1.35, s.divergence);
        float3 low = max(s.low, min(color, s.mean - radius));
        float3 high = min(s.high, max(color, s.mean + radius));
        float3 clipped = clamp(old, low, high);
        float error = luma(abs(clipped - old)) / (now + then + 1.e-4);
        flicker *= 1. - smoothstep(0.20, 0.50, error);
        float change = smoothstep(0.03, 0.25, error) * (1. - flicker);
        float blur = smoothstep(0.01, 0.35, length(displacement));
        float limit = lerp(20., 10., blur) - 4. * speed + (10. - 6. * blur) * flicker;
        float samples = min(round(32. * prior.data.x), limit);
        float trust = confidence * (1. - change) * (1. - 0.72 * s.divergence);
        float weight = trust * samples / (1. + samples);
        color = lerp(color, lerp(clipped, old, 0.90 * flicker), weight);
        count += samples * trust;
    }
    // Typed FP16 stores may truncate. Round once, so long feedback chains
    // do not slowly darken over time.
    result[p] = float4(f16tof32(f32tof16(clamp(color, 0., 65504.))), s.motion.w);
    // RGBA8: effective samples, signed luminance innovation, flicker, Z span.
    next_statistics[p] = saturate(float4(count / 32., (128. + 127. * residual) / 255., flicker, s.span));
}
