shared float cdf[64], guideMass[64];
void prepareGuide(uint probe) {
  uint bin = gl_LocalInvocationID.x;
  if (bin < 64u)
    guideMass[bin] = probes[probe].mass[bin / 4u][bin % 4u];
  barrier();
  if (bin == 0u) {
    float sum = 0.;
    for (uint j = 0u; j < 64u; ++j) {
      sum += guideMass[j];
      cdf[j] = sum;
    }
  }
  barrier();
}
shared uint chosen[48];
void prepareSequence(uint probe) {
  uint j = gl_LocalInvocationID.x;
  uint lane = gl_WorkGroupID.x;
  uint q = lightingCount(probe);
  if (j < 24u * (q / 56u)) {
    uint seed = hash(hash(probe) ^ hash(frame.x) ^ hash(frame.z + 127u) ^
                     (j / 24u) * 277803737u);
    float choice = (float(j % 24u) + rand(seed)) / 24. * cdf[63];
    // Same upper bound as the linear walk, including empty bins and ties.
    uint bin = 0u, hi = 63u;
    while (bin < hi) {
      uint mid = (bin + hi) / 2u;
      if (cdf[mid] <= choice)
        bin = mid + 1u;
      else
        hi = mid;
    }
    chosen[j] = cdf[63] > 0. ? bin : 64u;
    #ifndef SDF
    // Slots 160..207 are outside both the base and burst ray batches.
    rays[lane * raysPerProbe + 160u + j] =
        Ray(vec4(0), vec4(float(chosen[j]), 0, 0, 0));
    #endif
  }
#ifdef SDF
  barrier();
  if (j < 6u)
    rays[lane*raysPerProbe+144u+j] = Ray(vec4(0),vec4(chosen[j*4u],chosen[j*4u+1u],
        chosen[j*4u+2u],chosen[j*4u+3u]));
#endif
  barrier();
}
vec3 sampleDirection(uint index, uint probe, out float weight) {
  weight = 1.;
  float sum = cdf[63];
  uint batch = index / 56u, salt = batch * 277803737u;
  index %= 56u;
  if (!(sum > 0.) || isinf(sum))
    return direction(index, false, 56u, salt);
  vec3 d;
  uint bin;
  if (index < 32u) {
    d = direction(index, false, 32u, salt);
    bin = guideBin(d);
  } else {
    uint j = batch * 24u + index - 32u;
    bin = min(chosen[j], 63u);
    uint ordinal = uint(probes[probe].ordinal[bin / 4u][bin % 4u]);
    for (uint k = batch * 24u; k < j; ++k)
      ordinal += uint(chosen[k] == bin);
    uint key =
        hash(hash(probe) ^ hash(bin + 64u) ^ salt ^ hash(frame.z + 127u));
    uint cell = (ordinal ^ hash(key ^ hash(ordinal >> 4u))) & 15u;
    uint col = ((cell & 1u) << 1u) | ((cell >> 2u) & 1u);
    uint row = (cell & 2u) | ((cell >> 3u) & 1u);
    uint jitter = hash(key + 2u * ordinal + 1u);
    float phi =
        (float(bin % 8u) + (float(col) + rand(jitter)) * .25) * (2. * pi / 8.);
    float z =
        (float(bin / 8u) + (float(row) + rand(jitter + 1u)) * .25) * .25 - 1.;
    d = vec3(sqrt(max(0., 1. - z * z)) * vec2(cos(phi), sin(phi)), z);
  }
  weight = 56. / (32. + 24. * 64. * guideMass[bin] / sum);
  return d;
}
