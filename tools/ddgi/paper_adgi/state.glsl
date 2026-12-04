const uint sites = 34u * 16u * 22u;
const uvec3 dims = uvec3(34, 16, 22), groupDims = (dims + 2u) / 3u;
const uint groups = 12u * 6u * 8u;
const vec3 luma = vec3(.2126, .7152, .0722);
// Logical probe indices keep spatial neighborhoods contiguous across the
// physical ring seam.
layout(std430, binding = STATE_BINDING) buffer State {
  uvec4 work[sites];
  vec4 observation[8u * sites]; // distance, direct luminance, temporal trigger,
                                // static prior
  vec4 pilotLight[8u * sites];  // RGB and signed first hit
  vec2 guide[8u * sites];       // static with feedback, smoothed dynamic
  float smoothX[8u * sites], smoothY[8u * sites];
  float groupWeight[8u * groups];
  uint marked[groups], chain[5120], requests[64u * sites];
  vec4 lightCache[64u * sites]; // linear radiance, sample count
  vec4 depthCache[64u * sites]; // mean distance, second moment, back-face
                                // probability, count
};
uint linearIndex(uvec3 q, uvec3 size) {
  return q.x + size.x * (q.y + size.y * q.z);
}
uvec3 coords(uint i, uvec3 size) {
  return uvec3(i % size.x, i / size.x % size.y, i / (size.x * size.y));
}
uint physical(uint p) { return physicalSlot(coords(p, dims), 0u); }
uint proxy(uint p) { return linearIndex(coords(p, dims) / 3u, groupDims); }
uint hash(uint v) {
  v ^= v >> 16;
  v *= 0x7feb352du;
  v ^= v >> 15;
  v *= 0x846ca68bu;
  return v ^ (v >> 16);
}
float uniform01(uint n) { return float(hash(n) >> 8) * 5.960464477539063e-8; }
uint pilotSeed(uint i) {
  return hash(i ^ hash(frame.x / 2u) ^ hash(frame.z >> 8));
}
// 8 equal-area octants containing eight equal-area texels each.
vec3 direction(uint cell, vec2 jitter) {
  uint oct = cell / 8u, sub = cell % 8u;
  float y = (float(sub / 2u) + jitter.y) * .25;
  float a = (float(oct % 4u) + (float(sub % 2u) + jitter.x) * .5) * 1.570796327;
  float r = sqrt(max(0., 1. - y * y));
  return vec3(r * cos(a), oct < 4u ? y : -y, r * sin(a));
}
