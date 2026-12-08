"""Build the study-only, per-direction frame estimator in the private renderer."""

from build import compile_shader, replace


def instrument(renderer, shaders, *, curves=False, natural=False, local=False):
    # Append a count and FP32 mean RGB for each of the 64 bins. The original
    # cache, chain records and existing checkpoints keep their native offsets.
    replace(renderer / "src/ddgi/tracking.rs", "1106 * u64::from", "(1106 + 64 * 4) * u64::from")
    replace(
        shaders / "adgi-domain.glsl",
        "paperChain(n, lanes) <= uint(state.length());",
        "paperChain(n, lanes) + n * 64u * 4u <= uint(state.length());",
    )
    replace(
        shaders / "adgi-domain.glsl",
        "uint recordBase(",
        """uint frameBin(uint p, uint i) {
  return paperChain(probeCount(), laneCount()) + (64u * p + i) * 4u;
}
uint recordBase(""",
    )
    # Each pilot workgroup clears its own counters before pilot observations.
    # Later trace dispatches are ordered by the existing Graph state accesses.
    replace(
        shaders / "paper-pilot.comp",
        "  if (i == 0u) {\n    backCount",
        """  if (state[183] != 0u) {
    state[frameBin(p, i)] = 0u;
    state[frameBin(p, i + 32u)] = 0u;
    memoryBarrierBuffer();
  }
  if (i == 0u) {
    backCount""",
    )
    replace(
        shaders / "adgi-accumulate.glsl",
        "  adgiObserve(address, light, 3u, cap);",
        """  if (state[183] == 0u) {
    adgiObserve(address, light, 3u, cap);
    return;
  }
  uint offset = address - recordBase(0u);
  uint p = offset / adgiWords, i = (offset % adgiWords - lightCache) / lightStride;
  // An uncapped running mean within this frame, using the same per-texel lock.
  adgiObserve(frameBin(p, i), light, 3u, 0x7ffffffeu);""",
    )
    replace(
        shaders / "paper-resolve.comp",
        "  radiance[i] =",
        """  if (state[183] != 0u) {
    uint bin = frameBin(p, i), observations = state[bin];
    if (observations != 0u) {
      float alpha = state[light] == 0u ? 1. : 1. / float(state[183]);
      vec3 lightValue = mix(adgiLight(light), adgiLight(bin), alpha);
      for (uint c = 0u; c < 3u; ++c) state[light + 1u + c] = floatBitsToUint(lightValue[c]);
      state[light] = min(state[light] + observations, 63u);
    }
  }
  radiance[i] =""",
    )
    if curves:
        from curve_build import configure_shaders

        configure_shaders(renderer, shaders, natural=natural)
    if local:
        from local_build import configure_shaders as local_shaders

        local_shaders(renderer, shaders)
    for stage in ("pilot", "dynamic"):
        compile_shader(shaders, f"paper-{stage}.comp", f"metrics-paper-{stage}.spv", "-DDDGI_METRICS=1")
    compile_shader(shaders, "paper-resolve.comp", "paper-resolve.spv", target="vulkan1.1")
