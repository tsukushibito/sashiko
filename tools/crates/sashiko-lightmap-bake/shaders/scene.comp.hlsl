// Bake linear diffuse E/pi without multiplying by the receiver albedo.
// Build with DXC -spirv -fspv-target-env=vulkan1.3 -T cs_6_6 -E main.
#define BAKE_RAY_QUERY
#define BAKE_GEOMETRIC_POSITION
#include "../../sashiko-lighting/shaders/transport/scene_access.hlsli"

uint hash_word(uint v) {
    v ^= v >> 16; v *= 0x7feb352du; v ^= v >> 15; v *= 0x846ca68bu;
    return v ^ (v >> 16);
}

void integrate(Table t, Receiver receiver, inout uint seed, inout float3 direct, inout float3 indirect) {
    float3 normal = receiver.normal.xyz, position = receiver.p.xyz, weight = 1;
    float ao = 1;
    float4 sky = fetch(t, 2), sun = fetch(t, 3);
    float3 solar_direction = fetch(t, 4).xyz;
    [loop] for (uint depth = 0; depth <= 8; ++depth) {
        float3 origin = offset_ray(position, normal);
        float3 source = depth > 0 ? local_illuminance(t, origin, normal, seed) / PI : 0;
        float cosine = max(0., dot(normal, solar_direction));
        Hit blocker;
        if (depth > 0 && cosine > 0 && any(sun.rgb > 0) && !trace_ray(t, origin, solar_direction, 3.402823e38, true, blocker))
            source += sun.rgb * (cosine / PI);
        float u = random(seed), v = random(seed);
        float3 dir = hemisphere(normal, u, v);
        Hit hit;
        bool found = trace_ray(t, origin, dir, 3.402823e38, false, hit);
        source += ao * (found ? hit.emission : sky_radiance(t, dir, sky, sun.w));
        if (depth == 0) direct += source;
        else indirect += weight * source;
        if (!found) break;
        weight *= hit.diffuse * ao;
        ao = hit.ao;
        if (!any(weight > 0)) break;
        position = hit.position;
        normal = hit.n;
    }
}

groupshared float3 direct_sum[64], indirect_sum[64];
[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Table t = table();
    Receiver r = jobs[group.x];
    uint3 bits = asuint(r.p.xyz);
    uint seed = hash_word(bits.x ^ hash_word(bits.y ^ hash_word(bits.z)) ^ hash_word(lane)) ^ hash_word(asuint(r.normal.w));
    uint paths = asuint(r.p.w);
    paths = paths == 0 ? uint(fetch(t,1).x) : clamp(paths,1u,4096u);
    float3 direct = 0, indirect = 0;
    [loop] for (uint i=lane; i<paths; i+=64) integrate(t,r,seed,direct,indirect);
    direct_sum[lane] = direct;
    indirect_sum[lane] = indirect;
    [unroll] for (uint step=32; step>0; step>>=1) {
        GroupMemoryBarrierWithGroupSync();
        if (lane < step) {
            direct_sum[lane] += direct_sum[lane+step];
            indirect_sum[lane] += indirect_sum[lane+step];
        }
    }
    if (!lane) {
        result[2*group.x] = float4(direct_sum[0]/paths,1);
        result[2*group.x+1] = float4(indirect_sum[0]/paths,1);
    }
}
