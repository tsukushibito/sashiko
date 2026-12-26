// Layout shared with DdgiTracking::convergence_bytes(). One owner per physical
// slot.
struct RegionalProbe {
  vec4 mass[DDGI_REGIONAL_GUIDE_VECTORS];
  vec4 ordinal[DDGI_REGIONAL_GUIDE_VECTORS];
  // Six vec4s per interior irradiance texel. The first 32 short averages
  // use their spare w for the previous signed classification distances.
  vec4 history[DDGI_REGIONAL_HISTORY_VECTORS];
  // Mean signed vote, valid observation, local request (+1 burst, -1 pending),
  // last grant (uint bits).
  vec4 signal;
  // Signed lighting count (-56/-112 reuse geometry, -1 skips, 0 initializes
  // with 56), regional floor, last observation (uint bits), stable classifications.
  vec4 schedule;
};
layout(std430, binding = REGIONAL_BINDING) REGIONAL_ACCESS buffer RegionalState {
  // Sign, consecutive observations, latched sign, neutral observations.
  vec4 detector[2];
  // Elapsed seconds, floor (float bits), last-grant cutoff, exclusive tie end.
  // The SDF speed schedule uses zw for the previous sun and sky peaks instead.
  uvec4 clockState[2];
  RegionalProbe probes[];
};
const float skippedUpdate = -1.;
const float stableSamples = 180.;
const uint idlePeriod = 6u;
const float voteThreshold = .22;
bool staggerUpdates(uint level) { return (level == 0u ? nearRing.w : farRing.w) != 0u; }
// Compact selection keys in the ray scratch buffer. Each word contains
// independent slot flags and the vote of the cell with that index.
const uint eligibleBit = 1u, localBit = 2u, usableBit = 4u;
const uint positiveBit = 8u, negativeBit = 16u, settledBit = 32u;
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
bool reuseGeometry(uint p) { return probes[p].schedule.x < skippedUpdate; }
uint lightingCount(uint p) { return abs(probes[p].schedule.x) == 112. ? 112u : 56u; }
uint guideBin(vec3 d) {
  float phi = (d.x == 0. && d.y == 0.) ? 0. : atan(d.y, d.x);
  return min(7u, uint(8. * fract(phi / 6.28318530718 + 1.))) +
         8u * min(7u, uint(4. * (clamp(d.z, -1., 1.) + 1.)));
}
