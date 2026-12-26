#ifdef SDF
#include "sdf.glsl"
#else
layout(set = 0, binding = 15) uniform accelerationStructureEXT sceneTlas;
#endif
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
