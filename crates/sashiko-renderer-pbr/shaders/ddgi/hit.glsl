int intersect(vec3 p, vec3 d, float limit, float epsilon, out float distance) {
#ifdef SDF
#ifdef DDGI_METRICS
  countRay(metricKind);
#endif
  return sdfTrace(p, d, limit, epsilon, false, distance);
#else
  rayQueryEXT query;
#ifdef DDGI_METRICS
  countRay(metricKind);
#endif
  rayQueryInitializeEXT(query, sceneTlas,
                        gl_RayFlagsOpaqueEXT, 255, p, epsilon, d, limit);
  while (rayQueryProceedEXT(query)) {
  }
  distance = limit;
  if (rayQueryGetIntersectionTypeEXT(query, true) == gl_RayQueryCommittedIntersectionNoneEXT)
    return -1;
  distance = rayQueryGetIntersectionTEXT(query, true);
  return rayQueryGetIntersectionInstanceCustomIndexEXT(query, true) + rayQueryGetIntersectionPrimitiveIndexEXT(query, true);
#endif
}
// Resolve the near-field form factor without a binary hemisphere hit.
vec3 hitPanel(uint source, vec3 p, vec3 n, vec3 view, vec4 material, float roughnessTag,
              vec2 random) {
  Panel panel = panels[source];
  float window = rectWindow(panel, p);
  if (window == 0.) return vec3(0);
  vec3 u = panel.u.xyz, v = panel.v.xyz, center = panel.center.xyz;
  vec3 q = p - center;
  vec3 nearest =
      q - u * clamp(dot(q, u) / dot(u, u), -1, 1) - v * clamp(dot(q, v) / dot(v, v), -1, 1);
  if (dot(nearest, nearest) < max(dot(u, u), dot(v, v)))
    return window * integratePanel(source, p, n, view, material, roughnessTag);
  vec3 target = center + (2 * random.x - 1) * u + (2 * random.y - 1) * v;
  vec3 delta = target - p;
  float r2 = dot(delta, delta);
  vec3 l = delta * inversesqrt(r2);
  float weight = 4.0 * max(dot(n, l), 0) * abs(dot(l, cross(u, v))) / (pi * r2);
  return weight > 0 && panelVisible(source, p, n, target)
             ? window * weight * hitResponse(material, roughnessTag, n, view, l)
             : vec3(0);
}
