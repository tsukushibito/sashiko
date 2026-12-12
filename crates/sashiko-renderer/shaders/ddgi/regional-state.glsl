// Layout shared with DdgiTracking::convergence_bytes(). One owner per physical
// slot.
struct RegionalProbe {
  vec4 mass[16];
  vec4 ordinal[16];
  vec4 history[216]; // six vec4s per interior irradiance texel
  // Mean signed vote, valid observation, local request, last grant (uint bits).
  vec4 signal;
  // Lighting ray count, regional gain floor, last observation (uint bits), unused.
  vec4 schedule;
};
layout(std430, binding = REGIONAL_BINDING) REGIONAL_ACCESS buffer RegionalState {
  // Sign, consecutive observations, latched sign, neutral observations.
  vec4 detector[2];
  // Elapsed seconds, floor (float bits), last-grant cutoff, exclusive tie end.
  uvec4 clockState[2];
  RegionalProbe probes[];
};
// Compact selection keys in the ray scratch buffer. A slot's low two bits
// describe its own request. The high bits summarize the cell with that index.
const uint eligibleBit = 1u, localBit = 2u, usableBit = 4u;
const uint positiveBit = 8u, negativeBit = 16u;
uint requestFlags(uint p) {
  bool eligible = plan[p] > 0u && (plan[p] & 0x80000000u) == 0u &&
                  probes[p].signal.y == 1.;
  if (!eligible)
    return 0u;
  return eligibleBit | (probes[p].signal.z > 0. ? localBit : 0u);
}
uvec3 regionCorner(uint c, uvec3 dims) {
  return 4u * uvec3(c % dims.x, (c / dims.x) % dims.y, c / (dims.x * dims.y));
}
uint lightingCount(uint p) { return probes[p].schedule.x == 112. ? 112u : 56u; }
uint guideBin(vec3 d) {
  float phi = (d.x == 0. && d.y == 0.) ? 0. : atan(d.y, d.x);
  return min(7u, uint(8. * fract(phi / 6.28318530718 + 1.))) +
         8u * min(7u, uint(4. * (clamp(d.z, -1., 1.) + 1.)));
}
