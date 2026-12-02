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

float integratePanel(uint source, vec3 p, vec3 n) {
    Panel light = panels[source];
    vec3 u = light.u.xyz / 4.0, v = light.v.xyz / 4.0;
    if (abs(dot(normalize(cross(u, v)), light.center.xyz - p)) < originBias.w * 0.00004)
        return 0;
    float total = 0;
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 4; ++x) {
            vec3 target = light.center.xyz + (2 * x - 3) * u + (2 * y - 3) * v;
            float weight = tileWeight(target - p, u, v, n);
            if (weight > 0 && panelVisible(source, p, n, target))
                total += weight;
        }
    return total;
}
