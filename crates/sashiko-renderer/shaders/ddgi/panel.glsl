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
