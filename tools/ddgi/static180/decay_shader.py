"""Instrument the private fixed-budget renderer with two decaying estimators."""

from build import compile_shader, replace


def instrument(renderer, shaders):
    # Five words per bin: frame count and RGB, followed by uncapped update age.
    # Trace captures are short static runs. Reject overflow on readback.
    replace(
        renderer / "src/ddgi/tracking.rs",
        "1106 * u64::from",
        "(1106 + 64 * 5 + 32 * 5) * u64::from",
    )
    domain = shaders / "adgi-domain.glsl"
    replace(
        domain,
        "paperChain(n, lanes) <= uint(state.length());",
        "paperChain(n, lanes) + n * (64u + 32u) * 5u <= uint(state.length());",
    )
    replace(
        domain,
        "uint recordBase(",
        """uint decayBin(uint p, uint i) {
  return paperChain(probeCount(), laneCount()) + 5u * (64u * p + i);
}
bool decayFrozen() {
  return state[182] != 0u && frame.x - state[180] >= state[181];
}
float decayWeight(uint age) {
  uint curve = (state[183] - 1u) % 3u;
  float c = curve == 0u ? .5 : (curve == 1u ? 1. : 2.);
  return c / (float(age) + c);
}
uint recordBase(""",
    )
    replace(
        shaders / "variability.comp",
        "state[header + 2u] = 0u;",
        """state[header + 2u] = 0u;
            if (state[184] == 0u) state[180] = frame.x;""",
    )
    replace(
        shaders / "paper-pilot.comp",
        "  if (i == 0u) {\n    backCount",
        """  for (uint j = i; j < 64u; j += 32u) {
    uint bin = decayBin(p, j);
    state[bin] = 0u;
    if (state[180] == frame.x) state[bin + 4u] = 0u;
  }
  memoryBarrierBuffer();
  if (i == 0u) {
    backCount""",
    )
    accum = shaders / "adgi-accumulate.glsl"
    replace(
        accum,
        "      for (uint c =",
        """      if (channels == 3u && state[183] != 0u) {
        if (state[183] >= 4u && state[183] <= 6u) {
          uint offset = address - recordBase(0u);
          uint age = decayBin(offset / adgiWords, (offset % adgiWords - lightCache) / lightStride) + 4u;
          weight = decayWeight(state[age]);
          state[age]++;
        } else if (state[185] != 0u) {
          uint n = probeCount(), slot = atomicAdd(state[186], 1u);
          if (slot < 32u * n) {
            uint dst = decayBin(n, 0u) + 5u * slot;
            state[dst] = (address - decayBin(0u, 0u)) / 5u;
            state[dst+1u] = count;
            for (uint j = 0u; j < 3u; ++j) state[dst+2u+j] = floatBitsToUint(sampleValue[j]);
          }
        }
      }
      for (uint c =""",
    )
    replace(
        accum,
        "  adgiObserve(address, light, 3u, cap);",
        """  if (decayFrozen()) return;
  uint mode = state[183];
  if (mode == 0u || (mode >= 4u && mode <= 6u)) {
    adgiObserve(address, light, 3u, cap);
    return;
  }
  uint offset = address - recordBase(0u);
  uint bin = decayBin(offset / adgiWords, (offset % adgiWords - lightCache) / lightStride);
  adgiObserve(bin, light, 3u, 0x7ffffffeu);""",
    )
    resolve = shaders / "paper-resolve.comp"
    replace(
        resolve,
        "  if (state[base + activeWord]",
        """  if (decayFrozen() && state[182] == 2u) return;
  if (state[base + activeWord]""",
    )
    replace(
        resolve,
        "  radiance[i] =",
        """  uint mode = state[183], bin = decayBin(p, i);
  if (!decayFrozen() && (mode == 7u || (mode >= 1u && mode <= 3u)) && state[bin] != 0u) {
    float alpha = mode == 7u ? (state[light] == 0u ? 1. : 1./192.) : decayWeight(state[bin+4u]);
    vec3 result = mix(adgiLight(light), adgiLight(bin), alpha);
    for (uint j = 0u; j < 3u; ++j) state[light+1u+j] = floatBitsToUint(result[j]);
    state[light] = min(63u, state[light] + state[bin]);
    state[bin+4u]++;
  }
  if (i == 0u && !decayFrozen()) atomicMax(state[188], frame.x + 1u);
  radiance[i] =""",
    )
    for stage in ("pilot", "dynamic"):
        compile_shader(
            shaders,
            f"paper-{stage}.comp",
            f"metrics-paper-{stage}.spv",
            "-DDDGI_METRICS=1",
        )
    compile_shader(
        shaders, "paper-resolve.comp", "paper-resolve.spv", target="vulkan1.1"
    )
