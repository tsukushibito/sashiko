"""Use the complete linear estimator as the only irradiance history filter."""

from build import HERE, replace


def configure_estimator(blend, bins, *, hold=False):
    source = (HERE / "ea_history.glsl").read_text(encoding="utf-8")
    if hold:
        source = "#define EA_HOLD\n" + source
    replace(
        blend, "float classify(", f"#define EA_BINS {bins}\n{source}\nfloat classify("
    )
    replace(
        blend,
        "    float maxDistance",
        """    uint stats = slots * probeStride + 4u * EA_BINS * probe;
#if EA_BINS == 1
    if (bin == 0u) updateProbe(stats, first, end, lit);
    barrier();
#endif
    float maxDistance""",
    )
    text = blend.read_text(encoding="utf-8")
    begin = text.index("                    sampleValue = pow(")
    end = text.index("#ifdef VARIABILITY", begin)
    replace(
        blend,
        text[begin:end],
        """                    vec3 raw = max(sampleValue, vec3(0)), filtered;
#if EA_BINS == 1
                    filtered = mix(pow(previous, vec3(5)), raw * probeLimitRatio, probeGain);
#else
                    uint address = stats + 4u * i;
                    vec3 limited;
                    float gain;
                    updateEstimate(address, raw, limited, gain);
                    filtered = atlas[address].rgb;
#endif
                    next = pow(max(filtered, vec3(0)), vec3(0.2));
""",
    )
