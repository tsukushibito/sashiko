"""Add a private per-invocation observation log to the fixed-16 counter build."""

from build import compile_shader, replace


def instrument(renderer, shaders):
    # Fixed-16 shots only: 16 static slots per lane and 8 pilot slots per probe.
    replace(renderer / "src/ddgi/tracking.rs", "1106 * u64::from", "1322 * u64::from")
    replace(
        shaders / "adgi-accumulate.glsl",
        "void adgiObserve",
        "uint flickerSlot = 0xffffffffu;\nvoid adgiObserve",
    )
    replace(
        shaders / "adgi-accumulate.glsl",
        "      float weight =",
        """      uint logStart = paperChain(probeCount(), laneCount());
      if (channels == 3u && flickerSlot < probeCount() * 24u &&
          logStart + 9u * (flickerSlot + 1u) <= uint(state.length())) {
        uint dst = logStart + 9u * flickerSlot;
        uint offset = address - paperBase(probeCount(), 0u);
        state[dst] = frame.x + 1u;
        state[dst+1u] = (offset / adgiWords)*64u + (offset % adgiWords - lightCache)/lightStride;
        state[dst+2u] = count;
        for (uint j = 0u; j < 3u; ++j) {
          state[dst+3u+j] = state[address+1u+j];
          state[dst+6u+j] = floatBitsToUint(sampleValue[j]);
        }
      }
      float weight =""",
    )
    replace(
        shaders / "paper-walk.comp",
        "    paperSample(p, ray,",
        "    if (i - 2u < 16u) flickerSlot = lane * 16u + i - 2u;\n    paperSample(p, ray,",
    )
    replace(
        shaders / "paper-pilot.comp",
        "    adgiStoreLight(",
        "    flickerSlot = 16u * probeCount() + 8u * p + i;\n    adgiStoreLight(",
    )
    compile_shader(
        shaders, "paper-pilot.comp", "metrics-paper-pilot.spv", "-DDDGI_METRICS=1"
    )
