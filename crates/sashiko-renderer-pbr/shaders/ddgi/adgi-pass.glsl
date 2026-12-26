#define TRACKED
#include "grid.glsl"
#ifdef PAPER_TRACE
layout(std430, binding = 0) readonly buffer World { vec4 scene[]; };
layout(std430, binding = 3) coherent buffer Samples { uint state[]; };
#else
#define DDGI_FRAME_BINDING 0
layout(std430, binding = 1) buffer Samples { uint state[]; };
#endif
#ifdef PAPER_RESOLVE
layout(std430, binding = 2) buffer History { vec4 atlas[]; };
#else
layout(std430, binding = 2) readonly buffer History { vec4 atlas[]; };
#endif
#include "frame.glsl"
#include "adgi-domain.glsl"
#ifdef PAPER_TRACE
#ifdef DDGI_METRICS
#define METRICS_BINDING 4
#include "ray-metrics.glsl"
#endif
#include "gather.glsl"
#include "panel.glsl"
#include "hit.glsl"
#include "adgi-accumulate.glsl"
int paperIntersect(uint p, vec3 pos, vec3 d, out float t) {
  uint level = p / levelSize();
  float limit = levelStep(level).w, epsilon = levelOrigin(level).w * .004;
  t = limit;
  if (any(isnan(pos)) || any(isinf(pos)) || any(isnan(d)) || any(isinf(d)) ||
      !(abs(dot(d, d) - 1.) < .001 && epsilon >= 0. && limit > epsilon) || isinf(limit))
    return -1;
  int tri = intersect(pos, d, limit, epsilon, t);
  for (uint i = 0u; i < panelCount(); ++i) {
    float panel = panelDistance(panels[i], pos, d, t);
    if (panel < t) {
      t = panel;
      tri = -1;
    }
  }
  return tri;
}
vec3 paperRadiance(uint p, vec3 pos, vec3 d, uint seed, out float t, out float directY) {
  int tri = paperIntersect(p, pos, d, t);
  if (tri < 0) {
    vec3 miss = skyMiss(d, t, levelStep(p / levelSize()).w);
    directY = dot(miss, vec3(.2126, .7152, .0722));
    return miss;
  }
  vec4 normal = scene[uint(tri) * 2u], mat = scene[uint(tri) * 2u + 1u];
  vec3 n = normal.xyz;
  if (dot(n, d) > 0.)
    n = -n;
  vec3 diffuse = mat.rgb * (1. - (normal.w >= 1. ? clamp(mat.w, 0., 1.) : 0.));
  vec3 hit = pos + t * d, direct = diffuse * hitAmbient();
  if (abs(dot(n, n) - 1.) < .001) {
    direct += analyticLighting(hit, n, -d, mat, normal.w);
    for (uint i = 0u; i < panelCount(); ++i) {
      if (!any(greaterThan(panels[i].radiance.rgb, vec3(0))))
        continue;
      uint k = hash(seed ^ hash(i));
      direct += panels[i].radiance.rgb *
                hitPanel(i, hit, n, -d, mat, normal.w, vec2(rand(k), rand(k + 1u)));
    }
  }
  directY = dot(direct, vec3(.2126, .7152, .0722));
  return direct + (frame.x == 0u ? vec3(0) : diffuse * irradiance(hit, n, n - d));
}
void paperSample(uint p, vec3 d, uint seed, uint cap) {
  vec3 pos = gridPosition(p) + atlas[p * probeStride + metadata].xyz;
  float t, y;
#ifdef DDGI_METRICS
  metricProbe = p;
  metricKind = cap == 63u ? 2u : 3u;
#endif
  vec3 light = paperRadiance(p, pos, d, seed, t, y);
#ifdef DDGI_METRICS
  metricKind = 4u;
#endif
  paperIntersect(p, pos, -d, t);
  uint base = recordBase(p);
  adgiStoreLight(lightAddress(base, directionTexel(d, 8u)), light, cap);
  adgiStoreDistance(depthAddress(base, directionTexel(-d, 16u)),
                    t / length(levelStep(p / levelSize()).xyz), cap);
}
#endif
