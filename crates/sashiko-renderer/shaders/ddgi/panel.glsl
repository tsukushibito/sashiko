// Two-sided horizontal panel, fixed 2 m room and opaque visibility.
layout(constant_id = 0) const uint tlasLow = 0u;
layout(constant_id = 1) const uint tlasHigh = 0u;
const float pi = 3.14159265359;

// Finite, opaque, two-sided rectangles use current frame geometry for
// both probe and shadow rays (including switched-off panels).
float panelDistance(Panel light, vec3 p, vec3 d, float limit) {
    vec3 u = light.u.xyz, v = light.v.xyz, normal = cross(u, v);
    float denom = dot(normal, d);
    if (denom == 0.0)
        return limit;
    float t = dot(normal, light.center.xyz - p) / denom;
    if (!(t > originBias.w * 0.004 && t < limit))
        return limit;
    vec3 q = (p - light.center.xyz) + t * d;
    return abs(dot(q, u)) <= dot(u, u) && abs(dot(q, v)) <= dot(v, v) ? t : limit;
}
bool panelVisible(uint source, vec3 p, vec3 n, vec3 target) {
    float eps = originBias.w * 0.004;
    vec3 start = p + n * (3.0 * eps), delta = target - start;
    float r = length(delta);
    if (!(eps > 0 && r > 2.0 * eps) || isinf(r))
        return false;
    vec3 d = delta / r;
    for (uint i = 0u; i < panelCount(); ++i)
        if (i != source && panelDistance(panels[i], start, d, r - eps) < r - eps)
            return false;
    rayQueryEXT q;
    rayQueryInitializeEXT(q, accelerationStructureEXT(uvec2(tlasLow, tlasHigh)),
                          gl_RayFlagsOpaqueEXT | gl_RayFlagsTerminateOnFirstHitEXT, 255, start, eps,
                          d, r - eps);
    while (rayQueryProceedEXT(q)) {
    }
    return rayQueryGetIntersectionTypeEXT(q, true) == gl_RayQueryCommittedIntersectionNoneEXT;
}
// Integral of max(n dot L, 0) / pi over the tile's solid angle. Clip each
// edge at the horizon; the closing horizon arc must also enter the integral.
float tileWeight(vec3 center, vec3 u, vec3 vEdge, vec3 n) {
    const vec2 corners[4] = vec2[](vec2(-1, -1), vec2(1, -1), vec2(1, 1), vec2(-1, 1));
    vec3 clipped[8];
    int count = 0;
    vec3 previous = center - u + vEdge;
    float prevCos = dot(previous, n);
    for (int i = 0; i < 4; ++i) {
        vec3 v = center + corners[i].x * u + corners[i].y * vEdge;
        float c = dot(v, n);
        if ((prevCos > 0) != (c > 0))
            clipped[count++] = normalize(mix(previous, v, prevCos / (prevCos - c)));
        if (c > 0)
            clipped[count++] = normalize(v);
        previous = v;
        prevCos = c;
    }
    if (count < 3)
        return 0;
    vec3 a = clipped[count - 1];
    float sum = 0;
    for (int i = 0; i < count; ++i) {
        vec3 b = clipped[i], axis = cross(a, b);
        float sine = length(axis);
        if (sine > 0)
            sum += dot(n, axis) * atan(sine, dot(a, b)) / sine;
        a = b;
    }
    return clamp(abs(sum) / (2.0 * pi), 0, 1);
}

// BRDF times pi, since the existing panel measure contains 1/pi.
vec3 hitResponse(vec4 material, float roughnessTag, vec3 n, vec3 v, vec3 l) {
    if (roughnessTag < 1.0)
        return material.rgb; // Lambertian world record.
    float roughness = clamp(roughnessTag - 1.0, 0.0, 1.0);
    float metal = clamp(material.w, 0.0, 1.0);
    float nl = max(dot(n, l), 0.0), nv = max(dot(n, v), 0.0);
    vec3 halfVector = v + l;
    vec3 h = halfVector * inversesqrt(max(dot(halfVector, halfVector), 1e-12));
    float nh = clamp(dot(n, h), 0.0, 1.0), vh = clamp(dot(v, h), 0.0, 1.0);
    vec3 f0 = mix(vec3(0.04), material.rgb, metal);
    vec3 fresnel = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    // Each cube face has three directional samples per axis. Regularize
    // the indirect lobe to the 45-degree centre-to-edge angular step:
    // for GGX, half the slopes lie within atan(alpha) of the half-vector.
    const float minAlpha = 0.41421356; // tan(pi / 8)
    float alpha = max(roughness * roughness, minAlpha);
    float a2 = alpha * alpha;
    float denom = 1.0 + (a2 - 1.0) * nh * nh;
    float visibility = 0.5 / max(nv * sqrt(a2 + (1.0 - a2) * nl * nl) +
                                 nl * sqrt(a2 + (1.0 - a2) * nv * nv), 1e-6);
    return (1.0 - fresnel) * (1.0 - metal) * material.rgb +
           fresnel * (a2 / (denom * denom)) * visibility;
}

// Sum each visible tile's solid angle with its own incident direction.
vec3 integratePanel(uint source, vec3 p, vec3 n, vec3 view, vec4 material, float roughnessTag) {
    Panel light = panels[source];
    vec3 u = light.u.xyz / 4.0, v = light.v.xyz / 4.0;
    if (abs(dot(normalize(cross(u, v)), light.center.xyz - p)) < originBias.w * 0.00004)
        return vec3(0);
    vec3 total = vec3(0);
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 4; ++x) {
            vec3 target = light.center.xyz + (2 * x - 3) * u + (2 * y - 3) * v;
            float weight = tileWeight(target - p, u, v, n);
            if (weight > 0 && panelVisible(source, p, n, target))
                total += weight * hitResponse(material, roughnessTag, n, view, normalize(target - p));
        }
    return total;
}
