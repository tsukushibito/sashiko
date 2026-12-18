// Scene-linear HDR, top-left origin. All history is on the stable output grid.
Texture2D<float4> scene : register(t0, space0); // alpha: pre-exposure ratio
Texture2D<float4> motion_depth : register(t1, space0); // prev - now, predicted Z, current Z
Texture2D<float4> history : register(t2, space0); // alpha: linear Z
Texture2D<float4> statistics : register(t3, space0);
Texture2D<float4> reactive : register(t4, space0);
Texture2D<float4> archived : register(t6, space0);
cbuffer Projection : register(b5, space0) {
    float2 jitter;
    float2 jitter_delta;
    float has_history;
    float has_reactive;
    float filter_mode; // 0 bilinear, 1 four taps/axis, 2 six taps/axis
    float archive_exposure;
    float4 camera_projection[4];
    float4 archive_projection[4];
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
#ifdef SASHIKO_QUALITY
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> decision : register(u2, space1);
// Matches sashiko_qa_core::TAA_FLAGS. FP16 represents all ten bits exactly.
static uint quality_flags = 0u;
static float quality_weight = 0.;
static int2 quality_tap = 0;
#endif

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
    float3 detail;
    float importance;
    float upscale;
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

// A foreground tap owns its velocity and both depths. Keep a cut or
// a newly spawned surface invalid even if a neighbour has a valid vector.
void gather_motion(inout Footprint s, int2 p, float2 phase, float2 scale, float4 mv) {
    s.divergence = s.span = 0.;
    if (mv.z <= 0. || mv.w <= 0. || (all(scale == 1.) && all(jitter == 0.))) return;
    int2 end = size_of(motion_depth) - 1;
    float divergence = 0.;
    float2 slope_x = 0., slope_y = 0.;
    float2 curvature_x = 0., curvature_y = 0.;
    [unroll] for (int y = -1; y <= 1; ++y) {
        [unroll] for (int x = -1; x <= 1; ++x) {
            if ((x != 0 || y != 0) && (filter_mode != 0. || x == 0 || y == 0)) {
                float4 tap = motion_depth.Load(int3(clamp(p + int2(x,y), 0, end), 0));
#ifdef SASHIKO_QUALITY
                if (tap.w > 0. && tap.w < s.motion.w) quality_tap = int2(x,y);
#endif
                s.motion = (tap.w > 0. && tap.w < s.motion.w) ? tap : s.motion;
                s.far_z = max(s.far_z, tap.w);
                if (y == 0) {
                    slope_x += x * tap.xy;
                    curvature_x += tap.xy - mv.xy;
                }
                if (x == 0) {
                    slope_y += y * tap.xy;
                    curvature_y += tap.xy - mv.xy;
                }
                float2 diff = (mv.xy - tap.xy) * scale;
                divergence = max(divergence, dot(diff, diff));
            }
        }
    }
    s.span = saturate(1. - s.motion.w / max(s.far_z, 1.e-5));
    s.divergence = smoothstep(0.04, 2.25, divergence);
    // Project the actual output centre through a local affine motion
    // field. At depth steps and disocclusions the nearest surface wins.
    float2 curvature = max(abs(curvature_x), abs(curvature_y)) * scale;
    if (filter_mode != 0. && s.span < 0.02 && s.motion.z > 0. && all(curvature < 0.125)) {
        float2 dx = 0.5 * slope_x, dy = 0.5 * slope_y;
        float determinant = (1. + dx.x) * (1. + dy.y) - dx.y * dy.x;
        if (determinant > 0.5 && determinant < 2.) {
            s.motion.xy = mv.xy + phase.x * dx + phase.y * dy;
            s.divergence = min(s.divergence, saturate(abs(1. - determinant)));
        }
    }
}

Footprint gather_scene(int2 p, float2 phase, float2 scale) {
    int2 end = size_of(scene) - 1;
    int2 mv_end = size_of(motion_depth) - 1;
    float4 centre = scene.Load(int3(clamp(p, 0, end), 0));
    float4 mv = motion_depth.Load(int3(clamp(p, 0, mv_end), 0));
    Footprint s;
    s.low = s.high = centre.rgb;
    s.motion = mv;
    s.far_z = mv.w;
    s.exposure = centre.a;
    float3 sum = centre.rgb, squares = centre.rgb * centre.rgb, smooth_color = 0, sharp = 0;
    float2 centre_motion = (mv.xy - jitter_delta) * scale;
    float moving = smoothstep(0.04, 0.32, length(centre_motion));
    float radius2 = lerp(1.05, 1.15, moving);
    float3 splat = 0.;
    // The centre has zero colour difference, so it contributes only mass.
    float2 dc = phase * scale;
    float r = saturate(1. - dot(dc, dc) / radius2);
    float mass = r * r * r;
    [unroll] for (int y = -1; y <= 1; ++y) {
        [unroll] for (int x = -1; x <= 1; ++x) {
            if (x == 0 && y == 0) continue;
            int2 offset = int2(x, y);
            int2 q = p + offset;
            float3 c = scene.Load(int3(clamp(q, 0, end), 0)).rgb;
            float2 distance = float2(offset) - phase;
            float2 w = saturate(1. - abs(distance));
            float3 delta = c - centre.rgb;
            smooth_color += delta * (w.x * w.y);
            float2 k = quadratic(offset, phase);
            // A quadratic B-spline on sky samples damps ray-march noise
            // while reproducing a linear gradient at the shifted centre.
            if (mv.w >= 65504.) k += 0.125 * (3. * abs(float2(offset)) - 2.);
            // Accumulate actual subpixel observations into an output-sized
            // filter. A phase with no nearby observation carries little
            // information for this particular destination pixel.
            float2 d = distance * scale;
            float radial = saturate(1. - dot(d, d) / radius2);
            float weight = radial * radial * radial;
            splat += weight * delta;
            mass += weight;
            sharp += delta * (k.x * k.y);
            sum += c;
            squares += c * c;
            s.low = min(s.low, c);
            s.high = max(s.high, c);
        }
    }
    s.color = lerp(centre.rgb + smooth_color, clamp(centre.rgb + sharp, s.low, s.high), 0.875);
    // The integral of (1 - r^2/R^2)^3 on this disk is pi*R^2/4.
    // Sky radiance is already a stochastically sampled integral. Giving
    // individual cloud samples the weight of fine opaque geometry aliases
    // the ray-march sequence with the reconstruction phase.
    float upscale = s.motion.w >= 65504. ? 0. : saturate((max(scale.x,scale.y)-1.) * 3.);
    s.importance = lerp(1., clamp(mass * scale.x * scale.y * 1.27323954 / radius2, 0.008, 14.), upscale);
    float3 detail = mass > 1.e-5 ? clamp(centre.rgb + splat / mass, s.low, s.high) : s.color;
    s.mean = sum / 9.;
    // Preserve first moments on smooth gradients. Near edges and very
    // fine patterns the original subpixel observations carry more detail.
    float3 slope = abs(sharp);
    float3 variation = max(0., abs(s.mean - centre.rgb) - 1.e-5 * abs(centre.rgb));
    float3 sharpness = variation / (0.10 * slope + variation + 1.e-6);
    s.detail = lerp(s.color, detail, upscale * sharpness);
    s.upscale = upscale;
    s.sigma = sqrt(max(0., squares / 9. - s.mean * s.mean));
    gather_motion(s, p, phase, scale, mv);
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

struct HistoryKernel {
    float2 left, right;
    float2 before, after;
    float2 outer_left, outer_right;
};

// The coefficients approximate a fractional delay in the passband
// (weighted least-squares fit through 2.04 rad/sample, then tuned
// for repeated application). The stencil sums to zero at DC.
HistoryKernel history_kernel(float2 f) {
    // Correct a bilinear sample with second and fourth differences along
    // each axis. Odd terms restore phase at fractional velocities. All
    // corrections have zero DC and first moment, preserving linear ramps.
    float2 a = f * (1. - f);
    float2 skew = a * (1. - 2. * f);
    float2 c2 = a * (0.405 - 0.102 * a);
    float2 c3 = skew * (0.115 - 0.042 * a);
    float2 c4 = a * (0.242 + 0.154 * a);
    float2 c5 = skew * (0.094 + 0.065 * a);
    if (filter_mode <= 1.) {
        c2 = a * (0.71 + 0.12 * a);
        c3 = skew * (0.25 + 0.05 * a);
        c4 = c5 = 0.;
    }
    float2 dl = c2 * (1. - f) - c3, dr = c2 - dl;
    float2 cl = c4 * (1. - f) - c5, cr = c4 - cl;
    HistoryKernel k;
    k.left = 2. * dl - dr + 6. * cl - 4. * cr;
    k.right = 2. * dr - dl + 6. * cr - 4. * cl;
    k.before = -dl - 4. * cl + cr;
    k.after = -dr - 4. * cr + cl;
    k.outer_left = cl;
    k.outer_right = cr;
    return k;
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
    HistoryKernel kernel = history_kernel(f);
    float2 a = f * (1. - f);
    bool wide = filter_mode > 1.;
    float total = 0.;
    bool continuous = true;
    [unroll] for (int y = 0; y <= 1; ++y) {
        [unroll] for (int x = 0; x <= 1; ++x) {
            int2 q = min(base + int2(x, y), last);
            float4 tap = history.Load(int3(q, 0));
            float4 stats = statistics.Load(int3(min(q, stat_end), 0));
            float valid = correspondence(tap.a, stats.w, z, upper, tolerance, s.divergence);
            float2 filter = float2(x ? f.x : 1. - f.x, y ? f.y : 1. - f.y);
            float w = filter.x * filter.y;
            continuous = continuous && (w == 0. || valid == 1.);
            w *= valid;
            float2 correction = float2(x ? kernel.right.x : kernel.left.x, y ? kernel.right.y : kernel.left.y);
            core += tap.rgb * dot(correction, filter.yx);
            low = min(low, tap.rgb);
            high = max(high, tap.rgb);
            sum += tap.rgb * w;
            data += stats * w;
            total += w;
        }
    }
    int margin = wide ? 2 : 1;
    bool interior = (f.x == 0. || (base.x >= margin && base.x + 1 + margin <= last.x))
        && (f.y == 0. || (base.y >= margin && base.y + 1 + margin <= last.y));
    if (filter_mode != 0. && continuous && interior && any(a > 0.001)) {
        float3 edge = 0.;
        float2 depth_error = 0.;
        float3 peaks = 0.;
        [unroll] for (int k = 0; k <= 1; ++k) {
            float4 l = history.Load(int3(clamp(base + int2(-1,k), 0, last), 0));
            float4 r = history.Load(int3(min(base + int2(2,k), last), 0));
            float4 u = history.Load(int3(clamp(base + int2(k,-1), 0, last), 0));
            float4 d = history.Load(int3(min(base + int2(k,2), last), 0));
            float2 w = k ? f : 1. - f;
            edge += (kernel.before.x * l.rgb + kernel.after.x * r.rgb) * w.y
                  + (kernel.before.y * u.rgb + kernel.after.y * d.rgb) * w.x;
            float2 e = max(abs(float2(l.a,u.a)-z),abs(float2(r.a,d.a)-z));
            [branch] if (wide) {
                float4 l2 = history.Load(int3(clamp(base + int2(-2,k), 0, last), 0));
                float4 r2 = history.Load(int3(min(base + int2(3,k), last), 0));
                float4 u2 = history.Load(int3(clamp(base + int2(k,-2), 0, last), 0));
                float4 d2 = history.Load(int3(min(base + int2(k,3), last), 0));
                edge += (kernel.outer_left.x * l2.rgb + kernel.outer_right.x * r2.rgb) * w.y
                      + (kernel.outer_left.y * u2.rgb + kernel.outer_right.y * d2.rgb) * w.x;
                e = max(e, max(abs(float2(l2.a,u2.a)-z),abs(float2(r2.a,d2.a)-z)));
            }
            depth_error = max(depth_error, sign(w.yx) * e);
            peaks += (a.x * w.y) * min(abs(sum-l.rgb),abs(sum-r.rgb))
                   + (a.y * w.x) * min(abs(sum-u.rgb),abs(sum-d.rgb));
        }
        if ((f.x == 0. || depth_error.x <= tolerance + upper - z) &&
            (f.y == 0. || depth_error.y <= tolerance + upper - z)) {
            float3 pad = 0.96 * peaks;
            sum = clamp(sum + core + edge, max(0.,low-pad), high+pad);
        }
    }
    h.confidence = total;
    h.color = sum * (s.exposure / max(total, 1.e-5));
    h.data = data / max(total, 1.e-5);
    return h;
}

// Check whether a pixel whose last observation was occluded is consistent
// with an older, stationary surface. Moving objects have no correspondence
// beyond one frame. Reject them using both screen velocity and depth.
Prior recover(Prior recent, Footprint s, float2 p, float2 extent, float2 displacement, float mask) {
    if (archive_exposure <= 0. || recent.confidence >= 0.5 || mask > 0. ||
        !(s.motion.z > 0. && s.motion.w > 0. && s.motion.w < 65504.) ||
        s.divergence >= 0.25) return recent;
    float2 ndc = (p + 0.5) * (2. / extent) - 1.;
    float inv_z = rcp(s.motion.w);
    float4 last = camera_projection[0] * ndc.x + camera_projection[1] * ndc.y
                + camera_projection[2] + camera_projection[3] * inv_z;
    if (!(last.w > 0. && abs(last.w * s.motion.w - s.motion.z) <= max(0.01, 0.01 * s.motion.z)))
        return recent;
    float2 error = (last.xy / last.w - ndc) * (0.5 * extent) - displacement;
    if (!(dot(error, error) < 0.16)) return recent;
    float4 old = archive_projection[0] * ndc.x + archive_projection[1] * ndc.y
               + archive_projection[2] + archive_projection[3] * inv_z;
    if (!(old.w > 0. && old.z >= 0. && old.z <= old.w)) return recent;
    float2 q = (old.xy / old.w * 0.5 + 0.5) * extent - 0.5;
    int2 end = size_of(archived) - 1;
    if (!all(q >= 0.) || !all(q <= float2(end))) return recent;
    int2 base = clamp(int2(floor(q)), 0, end);
    float z = old.w * s.motion.w;
    float2 f = frac(q);
    float total = 0.;
    float3 rgb = 0.;
    [unroll] for (int y = 0; y < 2; ++y) {
        [unroll] for (int x = 0; x < 2; ++x) {
            float4 sample_color = archived.Load(int3(min(base + int2(x, y), end), 0));
            float w = (x ? f.x : 1. - f.x) * (y ? f.y : 1. - f.y);
            if (sample_color.a > 0. && abs(sample_color.a - z) <= max(0.01, z * 0.01)) {
                rgb += sample_color.rgb * w;
                total += w;
            }
        }
    }
    if (total < 0.75) return recent;
    rgb *= archive_exposure / total;
    // Only grant a short history to matches supported by today's lighting.
    float3 lo = max(s.low, s.mean - 2.25 * s.sigma);
    float3 hi = min(s.high, s.mean + 2.25 * s.sigma);
    if (luma(abs(clamp(rgb, lo, hi) - rgb)) > 0.06 * (luma(s.color) + luma(rgb) + 1.e-4))
        return recent;
    Prior restored;
    restored.color = rgb;
    restored.confidence = 0.90 * total;
    restored.data = float4(4. / 32., 128. / 255., 0., 0.);
#ifdef SASHIKO_QUALITY
    quality_flags |= 64u;
#endif
    return restored;
}

struct Accumulation {
    float3 color;
    float4 stats;
};

Accumulation accumulate(Footprint s, Prior prior, float2 displacement, float2 scale, float mask) {
    float confidence = prior.confidence * (1. - mask);
    float3 color = s.color;
    float count = max(0.25, s.importance);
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
        // An input pixel far from this output centre gives weak evidence
        // for rejecting a high-frequency feature. Still respond to large
        // changes and keep the nearest surface test authoritative.
        float protect = s.upscale * (1. - s.divergence)
            * (1. - smoothstep(0.45, 2.80, s.importance))
            * (1. - smoothstep(0.35, 0.56, error));
        float retention = max(0.90 * flicker, protect);
        float change = smoothstep(0.03, 0.25, error) * (1. - max(flicker,protect));
        float blur = smoothstep(0.01, 0.35, length(displacement));
        float limit = lerp(20., 10., blur) - 4. * speed + (10. - 6. * blur) * flicker;
        // A perforated surface can change coverage even under coherent
        // motion. Give it more time at low input density, but keep shorter
        // histories for flat texture detail and changing silhouettes.
        float coverage = smoothstep(0.02, 0.18, s.span) * (1. - s.divergence) * (1. - change);
        if (filter_mode > 1.) limit += blur * s.upscale * coverage * (4. + 6. * speed);
        if (filter_mode == 0.) limit *= 1. - 0.40 * blur;
        float samples = min(32. * prior.data.x, limit);
        if (all(scale == 1.)) samples = round(samples);
        float trust = confidence * (1. - change) * (1. - 0.72 * s.divergence);
        float settled = smoothstep(12., 20., samples) * (1. - blur) * (1. - change);
        float prior_weight = samples * (1. + 0.15 * s.upscale * settled + blur * 0.22 * flicker);
        float weight = trust * prior_weight / (s.importance + prior_weight);
#ifdef SASHIKO_QUALITY
        quality_weight = weight;
        if (any(clipped != old)) quality_flags |= 32u;
        if (change > 0.) quality_flags |= 128u;
#endif
        float3 current = lerp(color, s.detail, trust);
        float3 support = 0.60 * (s.high - s.low);
        float3 retained = lerp(clipped, old, retention);
        retained = lerp(retained, clamp(retained, s.low - support, s.high + support), saturate(2. * blur));
        color = lerp(current, retained, weight);
        count = lerp(count, s.importance + samples, trust);
    }
    Accumulation accumulated;
    accumulated.color = color;
    // RGBA8: effective samples, signed luminance innovation, flicker, Z span.
    accumulated.stats = saturate(float4(count / 32., (128. + 127. * residual) / 255.,
                                       flicker, s.span * (1. - s.divergence)));
    return accumulated;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint w, h, sw, sh;
    result.GetDimensions(w, h);
    next_statistics.GetDimensions(sw, sh);
    if (id.x >= min(w, sw) || id.y >= min(h, sh)) return;
#ifdef SASHIKO_QUALITY
    uint dw, dh;
    decision.GetDimensions(dw, dh);
    if (id.x >= dw || id.y >= dh) return;
#endif
    int2 p = int2(id.xy);
    float2 scale = float2(w, h) / float2(size_of(scene));
    float2 pos = (float2(p) + 0.5) / scale - 0.5 + clamp(jitter,-0.5,0.5);
    int2 origin = clamp(int2(floor(pos + 0.5)), -1, size_of(scene));
    Footprint s = gather_scene(origin, pos - float2(origin), scale);
    float2 displacement = (s.motion.xy - jitter_delta) * scale;
    // Suppress round-off in world position reconstruction at rest.
    float2 integer_motion = round(displacement);
    displacement = lerp(integer_motion, displacement, step(0.008, abs(displacement-integer_motion)));
    Prior prior = reproject(s, float2(p) + displacement);
    float mask = 0.;
    if (has_reactive != 0.) {
        mask = saturate(reactive.Load(int3(clamp(origin, 0, size_of(reactive) - 1), 0)).r);
    }
#ifdef SASHIKO_QUALITY
    float2 target = float2(p) + displacement;
    if (has_history == 0.) quality_flags |= 1u;
    else if (!(s.motion.z > 0. && s.motion.w > 0.)) quality_flags |= 2u;
    else if (!all(target >= 0.) || !all(target <= float2(size_of(history) - 1))) quality_flags |= 4u;
    else if (prior.confidence <= 0.) quality_flags |= 8u;
    else if (prior.confidence < 1.) quality_flags |= 512u;
    if (mask > 0.) quality_flags |= 16u;
    if (s.divergence > 0.) quality_flags |= 256u;
#endif
    prior = recover(prior, s, float2(p), float2(w, h), displacement, mask);
    Accumulation value = accumulate(s, prior, displacement, scale, mask);
    // Typed FP16 stores may truncate. Round once, so long feedback chains
    // do not slowly darken over time.
    result[p] = float4(f16tof32(f32tof16(clamp(value.color, 0., 65504.))), s.motion.w);
    next_statistics[p] = value.stats;
#ifdef SASHIKO_QUALITY
    decision[p] = float4(quality_weight, float(quality_flags), float2(quality_tap));
#endif
}
