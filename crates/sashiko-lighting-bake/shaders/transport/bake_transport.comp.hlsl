#include "scene_access.hlsli"

float3 incoming(Table t, float3 o, float3 d, uint scenario, uint seed) {
    float4 sky = fetch(t, 2 + 3 * scenario);
    float yaw = fetch(t, 3 + 3 * scenario).w;
    float3 sun = fetch(t, 3 + 3 * scenario).rgb;
    float3 light = fetch(t, 4 + 3 * scenario).xyz;
    float3 val = 0, weight = 1;
    Hit hit;
    [loop] for (uint bounce = 0; bounce < 2; bounce++) {
        if (!trace_ray(t, o, d, 3.402823e38, false, hit))
            return val + weight * sky_radiance(t,d,sky,yaw);
        o = offset_ray(o + d * hit.dist, hit.n);
        float cosine = max(dot(hit.n, light), 0);
        Hit blocker;
        if (cosine > 0 && trace_ray(t, o, light, 3.402823e38, true, blocker))
            cosine = 0;
        val += weight * (hit.emission + hit.diffuse * (sun * cosine + local_illuminance(t,o,hit.n,seed ^ 0x9e3779b9u)) / PI);
        weight *= hit.diffuse;
        float u = random(seed);
        float v = random(seed);
        d = hemisphere(hit.n, u, v);
    }
    return val + (trace_ray(t, o, d, 3.402823e38, true, hit) ? 0 : weight * sky_radiance(t,d,sky,yaw));
}
#ifdef BAKE_REFLECTION
// One pixel per group. Preserve the CPU sample sequence and accumulation order.
groupshared float3 samples_rgb[8];
[numthreads(8, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Table t = table();
    Receiver pixel = jobs[group.x];
    uint index = asuint(pixel.normal.w) + group.x;
    samples_rgb[lane] = incoming(t, pixel.p.xyz, pixel.normal.xyz, 0, index * 8 + lane);
    GroupMemoryBarrierWithGroupSync();
    if (lane == 0) {
        float3 sum = 0;
        [unroll] for (uint i = 0; i < 8; i++) sum += samples_rgb[i] * 0.125;
        Hit hit;
        float depth = pixel.p.w;
        if (trace_ray(t, pixel.p.xyz, pixel.normal.xyz, depth, false, hit)) depth = hit.dist;
        result[2 * group.x] = float4(sum, depth);
        result[2 * group.x + 1] = 0;
    }
}
#else
#ifdef BAKE_SURFACE
static const uint COEFFICIENTS = 1;
#elif defined(BAKE_L2)
static const uint COEFFICIENTS = 9;
#else
static const uint COEFFICIENTS = 4;
#endif
// Two scenario slots are always initialized, including the last odd key.
static const uint TERMS = 2 * COEFFICIENTS;
#ifdef BAKE_SURFACE
static const uint RESPONSE_TEXELS = TERMS;
static const uint RESPONSE_OFFSET = 0;
#else
static const uint RESPONSE_TEXELS = 2 + TERMS;
static const uint RESPONSE_OFFSET = 2;
#endif
#ifdef BAKE_SURFACE
groupshared uint open_directions[32];
#endif
groupshared float3 sums[32][TERMS];
[numthreads(32, 1, 1)] void main(uint3 group
                                 : SV_GroupID, uint lane
                                 : SV_GroupIndex) {
    Table t = table();
    uint job = group.x;
    Receiver rec = jobs[job];
    float3 origin = rec.p.xyz;
#ifdef BAKE_SURFACE
    bool volume = false;
#else
    bool volume = all(rec.normal.xyz == 0.0);
#endif
    if (!volume)
        origin = offset_ray(origin, rec.normal.xyz);
    uint samples = clamp(number(fetch(t, 1).x), 1u, 4096u);
    uint count = clamp(number(fetch(t,1).y),1u,16u);
    uint first = min(number(rec.normal.w), count-1u);
    uint scenarios = min(count-first,2u);
    [unroll] for (uint k = 0; k < TERMS; k++) sums[lane][k] = 0;
    [loop] for (uint j = lane; j < samples; j += 32) {
        float u = (j + 0.5) / samples, v = reversebits(j) * 2.3283064365386963e-10;
        float3 uniform_ray = volume ? sphere_ray(u, v) : hemisphere(rec.normal.xyz, u, v);
        [loop] for (uint side = 0; side < scenarios; side++) {
            float4 sample_ray = float4(uniform_ray, 1.);
            uint light = 2 + 3 * (first + side);
            float distribution = fetch(t, light + 2).w;
            if (distribution >= 0.)
                sample_ray = mixture_ray(t, number(distribution), fetch(t, light + 1).w, rec.normal.xyz, volume, j, samples);
            float3 d = sample_ray.xyz;
            float3 l = 0.;
            if (sample_ray.w > 0.)
                l = incoming(t, origin, sample_ray.xyz, first+side, j) * (sample_ray.w * PI / samples);
            uint base = COEFFICIENTS * side;
            sums[lane][base] += l;
#ifndef BAKE_SURFACE
            [unroll] for (uint axis = 0; axis < 3; axis++) sums[lane][base + axis + 1] +=
                l * (2 * d[axis]);
#endif
#ifdef BAKE_L2
            sums[lane][base + 4] += l * (3.75 * d.x * d.y);
            sums[lane][base + 5] += l * (3.75 * d.y * d.z);
            sums[lane][base + 6] += l * (3.75 * d.x * d.z);
            sums[lane][base + 7] += l * (0.9375 * (d.x * d.x - d.y * d.y));
            sums[lane][base + 8] += l * (0.3125 * (3 * d.z * d.z - 1));
#endif
        }
    }
#ifdef BAKE_SURFACE
    uint visible = 0u;
    if (lane < 24u) {
        float3 ray = normalize(float3((lane & 4u) == 0u ? 1.0 : -1.0,
            (lane & 2u) == 0u ? 0.5 : -0.5, (lane & 1u) == 0u ? 0.5 : -0.5));
        ray = lane < 8u ? ray : (lane < 16u ? ray.zxy : ray.yzx);
        Hit blocker;
        if (dot(ray,rec.normal.xyz) > 0.0 && !trace_ray(t,origin,ray,3.402823e38,true,blocker))
            visible = 1u << lane;
    }
    open_directions[lane] = visible;
#endif
    GroupMemoryBarrierWithGroupSync();
    if (lane < TERMS) {
        float3 total = 0;
        [unroll] for (uint l = 0; l < 32; l++) total += sums[l][lane];
        uint mask = 0u;
#ifdef BAKE_SURFACE
        [unroll] for (uint bit = 0u; bit < 24u; bit++) mask |= open_directions[bit];
#endif
        result[RESPONSE_TEXELS * job + RESPONSE_OFFSET + lane] = float4(total, float(mask));
    }
#ifndef BAKE_SURFACE
    if (lane < 2) {
        float3 distances = rec.p.w;
        if (volume && first == 0u) {
            [unroll] for (uint axis = 0; axis < 3; axis++) {
                float3 d = 0;
                d[axis] = lane == 0 ? -1 : 1;
                Hit hit;
                if (trace_ray(t, origin, d, rec.p.w, false, hit))
                    distances[axis] = hit.dist;
            }
        }
        result[RESPONSE_TEXELS * job + lane] = float4(distances, 0);
    }
#endif
}
#endif
