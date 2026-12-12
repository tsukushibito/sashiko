vec4 gatherLevel(vec3 p, vec3 n, vec3 surfaceBias, uint level, out float edge) {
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
    vec3 biased = local + surfaceBias * origin.w;
    vec3 cell = clamp(biased / stepM.xyz, vec3(0), vec3(size - 1u));
    ivec3 base = min(ivec3(cell), ivec3(size - 2u));
    vec3 f = cell - base;
    uvec4 lightIds;
    vec4 lightWeights;
    octWeights(n, lightInterior, lightIds, lightWeights);
#ifdef REGIONAL
    // Wrap the two coordinates of each axis once per hit. physicalSlot
    // otherwise performs the same integer divisions for all eight corners.
    uvec3 lo = uvec3(base), hi = lo + 1u;
    uint levelBase = 0u;
    if (frame.w != 0u) {
        lo = (lo + ring(level)) % size;
        hi = mix(lo + 1u, uvec3(0), equal(lo + 1u, size));
        levelBase = level * levelSize();
    }
    uvec3 pitch = uvec3(1u, size.x, size.x * size.y);
    lo *= pitch;
    hi *= pitch;
#endif
    for (uint i = 0u; i < 8u; ++i) {
        ivec3 offset = ivec3(i & 1u, (i >> 1u) & 1u, i >> 2u);
        ivec3 ijk = base + offset;
#ifdef REGIONAL
        uvec3 coord = mix(lo, hi, notEqual(offset, ivec3(0)));
        uint slot = levelBase + coord.x + coord.y + coord.z;
        uint probe = min(slot, uint(atlas.length()) / probeStride - 1u);
#else
        uint probe = min(physicalSlot(uvec3(ijk), level), uint(atlas.length()) / probeStride - 1u);
#endif
        uint start = probe * probeStride;
        vec4 data = atlas[start + metadata];
        if (data.w <= 0.)
            continue;
        vec3 probeLocal = vec3(ijk) * stepM.xyz + data.xyz;
        vec3 delta = biased - probeLocal;
        float distanceToProbe = length(delta);
        vec3 dir = delta / max(distanceToProbe, 1e-7);
        uvec4 visIds;
        vec4 visWeights;
        octWeights(dir, distanceInterior, visIds, visWeights);
        vec2 moments = vec2(0);
        vec3 bounce = vec3(0);
        for (uint j = 0u; j < 4u; ++j) {
            moments += visWeights[j] * (2. * atlas[start + distanceBase + visIds[j]].xy);
            bounce += lightWeights[j] * atlas[start + lightIds[j]].rgb;
        }
        float variance = abs(moments.y - moments.x * moments.x);
        float beyond = max(0., distanceToProbe - moments.x);
        float visibility = beyond == 0. ? 1. : pow(variance / (variance + beyond * beyond), 3.);
        vec3 trilinear = max(vec3(0.001), mix(1. - f, f, vec3(offset)));
        vec3 toProbe = probeLocal - local;
        float wrap = 0.5 + 0.5 * dot(toProbe / max(length(toProbe), 1e-8), n);
        float w = max(1e-6, (wrap * wrap + 0.2) * max(0.05, visibility));
        if (w < 0.2)
            w *= w * w * 25.;
        w *= trilinear.x * trilinear.y * trilinear.z;
        indirect += w * pow(max(bounce, vec3(0)), vec3(2.5));
        weightSum += w;
    }
    if (weightSum <= 0.)
        return vec4(0);
    vec3 mean = indirect / weightSum;
    return vec4(2. * mean * mean, 1.); // E/pi
}
vec3 irradiance(vec3 p, vec3 n, vec3 surfaceBias) {
    float edge;
    vec4 nearLight = gatherLevel(p, n, surfaceBias, 0u, edge);
    if (frame.w != 2u || (nearLight.w > 0. && edge >= 1.))
        return nearLight.rgb;
    float unused;
    vec4 farLight = gatherLevel(p, n, surfaceBias, 1u, unused);
    return farLight.w > 0. ? mix(farLight.rgb, nearLight.rgb, nearLight.w * edge) : nearLight.rgb;
}
