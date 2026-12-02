// Two-sided horizontal panel, fixed 2 m room and opaque visibility.
layout(constant_id = 0) const uint tlasLow = 0u;
layout(constant_id = 1) const uint tlasHigh = 0u;
const float pi = 3.14159265359;

bool panelVisible(vec3 p, vec3 n, vec3 target) {
    vec3 start = p + n * 0.0003;
    vec3 delta = target - start;
    float r = length(delta);
    // Ordered bounds also reject invalid raw buffer inputs before the native query.
    if (!(r > 0.0002 && r < 5.0))
        return false;
    rayQueryEXT q;
    rayQueryInitializeEXT(q, accelerationStructureEXT(uvec2(tlasLow, tlasHigh)),
                          gl_RayFlagsOpaqueEXT | gl_RayFlagsTerminateOnFirstHitEXT,
                          255, start, 0.0001, delta / r, r - 0.0001);
    while (rayQueryProceedEXT(q)) {}
    return rayQueryGetIntersectionTypeEXT(q, true) == gl_RayQueryCommittedIntersectionNoneEXT;
}

bool hasPanel() {
    return all(greaterThan(scene[2].xy, vec2(0))) &&
           any(greaterThan(scene[3].rgb, vec3(0))) && uintBitsToFloat(frame.y) > 0.0;
}

// Integral of max(n dot L, 0) / pi over the tile's solid angle. Clip each
// edge at the horizon; the closing horizon arc must also enter the integral.
float tileWeight(vec3 center, vec2 halfSize, vec3 n) {
    const vec2 corners[4] = vec2[](vec2(-1,-1), vec2(1,-1), vec2(1,1), vec2(-1,1));
    vec3 clipped[8];
    int count = 0;
    vec3 previous = center + vec3(-halfSize.x, 0, halfSize.y);
    float prevCos = dot(previous, n);
    for (int i = 0; i < 4; ++i) {
        vec2 offset = corners[i] * halfSize;
        vec3 v = center + vec3(offset.x, 0, offset.y);
        float c = dot(v, n);
        if ((prevCos > 0) != (c > 0))
            clipped[count++] = normalize(mix(previous, v, prevCos / (prevCos - c)));
        if (c > 0)
            clipped[count++] = normalize(v);
        previous = v;
        prevCos = c;
    }
    if (count < 3) return 0;
    vec3 a = clipped[count - 1];
    float sum = 0;
    for (int i = 0; i < count; ++i) {
        vec3 b = clipped[i], axis = cross(a,b);
        float sine = length(axis);
        if (sine > 0)
            sum += dot(n, axis) * atan(sine, dot(a,b)) / sine;
        a = b;
    }
    return clamp(abs(sum) / (2.0 * pi), 0, 1);
}

float integratePanel(vec3 p, vec3 n) {
    if (!hasPanel() || abs(scene[1].y - p.y) < 1e-6) return 0;
    const int side = 4;
    vec2 size = scene[2].xy / float(side);
    float total = 0;
    for (int z = 0; z < side; ++z) {
        for (int x = 0; x < side; ++x) {
            vec2 offset = (vec2(x, z) + 0.5 - 0.5 * float(side)) * size;
            vec3 target = scene[1].xyz + vec3(offset.x, 0, offset.y);
            float weight = tileWeight(target - p, 0.5 * size, n);
            if (weight > 0 && panelVisible(p, n, target))
                total += weight;
        }
    }
    return total;
}
