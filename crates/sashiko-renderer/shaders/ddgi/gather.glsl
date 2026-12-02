// Included by trace (previous generation) and evaluation (updated generation).
vec3 probeOffset(uint start) {
    return vec3(atlas[start].moments.w, atlas[start + 1u].moments.w, atlas[start + 2u].moments.w);
}
vec4 gatherLevel(vec3 p, vec3 n, uint level, out float edge) {
    vec4 origin = levelOrigin(level), stepM = levelStep(level);
    edge = 0;
    vec3 indirect = vec3(0);
    float weightSum = 0.0;
    if (any(isnan(p)) || any(isinf(p)) || any(isnan(n)) || any(isinf(n)))
        return vec4(0);
    uvec3 size = gridSize();
    vec3 local = p - origin.xyz;
    vec3 tolerance = max(stepM.xyz * 1e-5, abs(origin.xyz) * 2.4e-7);
    if (!validGrid() || any(lessThan(local, vec3(-origin.w) - tolerance)) ||
        any(greaterThan(local, stepM.xyz * vec3(size - 1u) + origin.w + tolerance)))
        return vec4(0);
    vec3 boundary =
        min(local + origin.w, stepM.xyz * vec3(size - 1u) + origin.w - local) / stepM.xyz;
    edge = clamp(min(boundary.x, min(boundary.y, boundary.z)), 0., 1.);
    vec3 biased = local + n * origin.w;
    vec3 cell = clamp(biased / stepM.xyz, vec3(0), vec3(size - 1u));
    ivec3 base = min(ivec3(cell), ivec3(size - 2u));
    vec3 f = cell - base;
    uvec4 lightIds;
    vec4 lightWeights;
    faceWeights(n, lightIds, lightWeights);
    for (uint i = 0u; i < 8u; ++i) {
        ivec3 offset = ivec3(i & 1u, (i >> 1u) & 1u, i >> 2u);
        ivec3 ijk = base + offset;
        uint probe = min(physicalSlot(uvec3(ijk), level), uint(atlas.length()) / bins - 1u);
        uint start = probe * bins;
        if (atlas[start].moments.z < 0.5)
            continue;
        vec3 delta = biased - vec3(ijk) * stepM.xyz;
        if (frame.y != 0u) {
            vec3 plane = vec3(atlas[start + 3u].moments.w, atlas[start + 4u].moments.w,
                              atlas[start + 5u].moments.w);
            vec3 receiver = local / stepM.xyz - vec3(ijk);
            if (dot(plane, receiver) < atlas[start + 6u].moments.w - 1e-5)
                continue;
            delta -= probeOffset(start) * stepM.xyz;
        }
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
    return weightSum > 1e-10 ? vec4(indirect / weightSum, 1) : vec4(0);
}

vec3 irradiance(vec3 p, vec3 n) {
    float edge;
    vec4 nearLight = gatherLevel(p, n, 0u, edge);
    if (frame.w != 2u || (nearLight.w > 0. && edge >= 1.))
        return nearLight.rgb;
    float unused;
    vec4 farLight = gatherLevel(p, n, 1u, unused);
    return farLight.w > 0. ? mix(farLight.rgb, nearLight.rgb, nearLight.w * edge) : nearLight.rgb;
}
