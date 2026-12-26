#include "variability.glsl"
#include "adgi-layout.glsl"
uint probeCount() { return levelSize() * clamp(frame.w, 1u, 2u); }
uint laneCount() { return plan[uint(plan.length()) - DDGI_TAIL_WORDS + DDGI_UPDATE_COUNT]; }
bool paperReady() {
  if (uint(plan.length()) < DDGI_TAIL_WORDS || !validGrid())
    return false;
  uint n = probeCount(), lanes = laneCount();
  return n <= 65535u && n <= uint(atlas.length()) / probeStride &&
         n <= uint(plan.length()) - DDGI_TAIL_WORDS && lanes > 0u && lanes <= n &&
         paperChain(n, lanes) <= uint(state.length());
}
uint recordBase(uint p) { return paperBase(probeCount(), p); }
uint hash(uint v) {
  v ^= v >> 16;
  v *= 0x7feb352du;
  v ^= v >> 15;
  v *= 0x846ca68bu;
  return v ^ (v >> 16);
}
float rand(uint v) { return float(hash(v) >> 8) * 5.960464477539063e-8; }
uvec3 logicalCoordOf(uint p) {
  uvec3 s = gridSize();
  return (uvec3(p % s.x, p / s.x % s.y, p / (s.x * s.y) % s.z) + s - ring(p / levelSize())) % s;
}
uint proxyOf(uint p) { return physicalSlot((logicalCoordOf(p) / 3u) * 3u, p / levelSize()); }
uint octantOf(vec3 d) { return uint(d.x < 0.) | (uint(d.y < 0.) << 1u) | (uint(d.z < 0.) << 2u); }
vec3 octantSample(uint oct, float a, float b) {
  float r = sqrt(max(0., 1. - a * a)), angle = b * 1.570796327;
  return vec3(r * cos(angle), r * sin(angle), a) * vec3((oct & 1u) == 0u ? 1. : -1.,
                                                        (oct & 2u) == 0u ? 1. : -1.,
                                                        (oct & 4u) == 0u ? 1. : -1.);
}
uint directionTexel(vec3 d, uint width) {
  uvec2 uv = min(uvec2((octEncode(d) * .5 + .5) * float(width)), uvec2(width - 1u));
  return uv.x + uv.y * width;
}
mat4 paperView() {
  uint key = uint(plan.length()) - DDGI_TAIL_WORDS;
  mat4 view;
  for (uint i = 0u; i < 16u; ++i)
    view[i / 4u][i % 4u] = uintBitsToFloat(plan[key + DDGI_VIEW + i]);
  return view;
}
bool inFrustum(mat4 view, vec3 pos, float margin) {
  vec4 clip = view * vec4(pos, 1.);
  return clip.w > 0. && all(lessThanEqual(abs(clip.xy), vec2(margin * clip.w))) &&
         clip.z >= (1. - margin) * clip.w && clip.z <= margin * clip.w;
}
// Eq. 10. The homogeneous inverse of the clip-space depth axis gives the
// optical center for a perspective projection and a point at infinity for
// an orthographic projection, where only frustum culling applies.
float cameraPrior(mat4 view, vec3 pos, uint level) {
  vec4 eye = inverse(view) * vec4(0, 0, 1, 0);
  if (abs(eye.w) < 1e-6)
    return 1.;
  return exp(-max(length(pos - eye.xyz / eye.w) - levelStep(level).w, 0.));
}
