// Included by trace (previous generation) and evaluation (updated generation).
void irradiance(vec3 p, vec3 n, out vec3 indirect, out vec3 full) {
    indirect = full = vec3(0);
    float weightSum = 0.0;
    if (any(isnan(p)) || any(isinf(p)) || any(isnan(n)) || any(isinf(n)))
        return;
    vec3 biased = clamp(p, vec3(-2), vec3(3)) + n * 0.025;
    vec3 cell = clamp((biased - origin) / spacing, vec3(0), vec3(7));
    ivec3 base = min(ivec3(cell), ivec3(6));
    vec3 f = cell - base;
    uvec4 lightIds;
    vec4 lightWeights;
    faceWeights(n, lightIds, lightWeights);
    for (uint i = 0u; i < 8u; ++i) {
        ivec3 offset = ivec3(i & 1u, (i >> 1u) & 1u, i >> 2u);
        ivec3 ijk = base + offset;
        uint probe = uint(ijk.x + 8 * ijk.y + 64 * ijk.z);
        uint start = probe * bins;
        if (atlas[start].moments.z < 0.5)
            continue;
        vec3 delta = biased - gridPosition(probe);
        float distanceToProbe = length(delta);
        vec3 dir = delta / max(distanceToProbe, 1e-7);
        uvec4 visIds;
        vec4 visWeights;
        faceWeights(dir, visIds, visWeights);
        vec2 moments = vec2(0);
        vec3 bounce = vec3(0), total = vec3(0);
        for (uint j = 0u; j < 4u; ++j) {
            moments += visWeights[j] * atlas[start + visIds[j]].moments.xy;
            bounce += lightWeights[j] * atlas[start + lightIds[j]].indirect.rgb;
            total += lightWeights[j] * atlas[start + lightIds[j]].full.rgb;
        }
        float variance = max(1e-6, moments.y - moments.x * moments.x);
        float beyond = max(0.0, distanceToProbe - moments.x);
        float visibility = pow(variance / (variance + beyond * beyond), 3.0);
        vec3 trilinear = mix(1.0 - f, f, vec3(offset));
        float w = trilinear.x * trilinear.y * trilinear.z * visibility *
                  max(0.02, 0.5 - 0.5 * dot(dir, n));
        indirect += w * bounce;
        full += w * total;
        weightSum += w;
    }
    if (weightSum > 1e-10) {
        indirect /= weightSum;
        full /= weightSum;
    }
}
