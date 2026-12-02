// Included by trace (previous generation) and evaluation (updated generation).
vec3 irradiance(vec3 p, vec3 n) {
    vec3 indirect = vec3(0);
    float weightSum = 0.0;
    if (any(isnan(p)) || any(isinf(p)) || any(isnan(n)) || any(isinf(n)))
        return vec3(0);
    uvec3 size = gridSize();
    vec3 local = p - originBias.xyz;
    vec3 tolerance = max(stepLimit.xyz * 1e-5, abs(originBias.xyz) * 2.4e-7);
    if (!validGrid() || any(lessThan(local, vec3(-originBias.w) - tolerance)) ||
        any(greaterThan(local, stepLimit.xyz * vec3(size - 1u) + originBias.w + tolerance)))
        return vec3(0);
    vec3 biased = local + n * originBias.w;
    vec3 cell = clamp(biased / stepLimit.xyz, vec3(0), vec3(size - 1u));
    ivec3 base = min(ivec3(cell), ivec3(size - 2u));
    vec3 f = cell - base;
    uvec4 lightIds;
    vec4 lightWeights;
    faceWeights(n, lightIds, lightWeights);
    for (uint i = 0u; i < 8u; ++i) {
        ivec3 offset = ivec3(i & 1u, (i >> 1u) & 1u, i >> 2u);
        ivec3 ijk = base + offset;
        uint probe = min(uint(ijk.x) + size.x * (uint(ijk.y) + size.y * uint(ijk.z)),
                         uint(atlas.length()) / bins - 1u);
        uint start = probe * bins;
        if (atlas[start].moments.z < 0.5)
            continue;
        vec3 delta = biased - vec3(ijk) * stepLimit.xyz;
        float distanceToProbe = length(delta);
        vec3 dir = delta / max(distanceToProbe, 1e-7);
        uvec4 visIds;
        vec4 visWeights;
        faceWeights(dir, visIds, visWeights);
        vec2 moments = vec2(0);
        vec3 bounce = vec3(0);
        for (uint j = 0u; j < 4u; ++j) {
            moments += visWeights[j] * atlas[start + visIds[j]].moments.xy;
            bounce += lightWeights[j] * atlas[start + lightIds[j]].indirect.rgb;
        }
        float variance = max(1e-6, moments.y - moments.x * moments.x);
        float beyond = max(0.0, distanceToProbe - moments.x);
        float visibility = pow(variance / (variance + beyond * beyond), 3.0);
        vec3 trilinear = mix(1.0 - f, f, vec3(offset));
        float w = trilinear.x * trilinear.y * trilinear.z * visibility *
                  max(0.02, 0.5 - 0.5 * dot(dir, n));
        indirect += w * bounce;
        weightSum += w;
    }
    return weightSum > 1e-10 ? indirect / weightSum : vec3(0);
}
