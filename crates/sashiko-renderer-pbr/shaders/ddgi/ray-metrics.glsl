// Two trailing uvec4 rows per physical probe, cleared by the relocation pass.
// Actual RayQuery initializations only. Timings are taken in a separate build.
layout(std430, binding = METRICS_BINDING) buffer RayMetrics { uint rayMetrics[]; };
uint metricProbe, metricKind;
void countRay(uint kind) {
  uint slots = uint(atlas.length()) / probeStride;
  uint end = uint(rayMetrics.length());
  if (metricProbe < slots && end >= 8u * slots)
    atomicAdd(rayMetrics[end - 8u * (slots - metricProbe) + kind], 1u);
}
