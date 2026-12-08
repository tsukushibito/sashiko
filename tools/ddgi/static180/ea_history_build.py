"""Use the complete linear estimator as the only irradiance history filter."""

from build import HERE, replace


def configure_estimator(blend, bins, *, hold_define=None, stride=4):
    source = (HERE / "ea_history.glsl").read_text(encoding="utf-8")
    if hold_define:
        source = f"#define {hold_define}\n" + source
    if hold_define == "EA_HISTORY_CAUSE":
        source = "#define EA_PERSISTENT\n" + source + (HERE / "history_cause.glsl").read_text()
    replace(
        blend, "float classify(", f"#define EA_BINS {bins}\n#define EA_STRIDE {stride}u\n{source}\nfloat classify("
    )
    replace(
        blend,
        "    float maxDistance",
        """    uint stats = slots * probeStride + EA_STRIDE * EA_BINS * probe;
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
                    uint address = stats + EA_STRIDE * i;
#ifdef EA_NORMALIZATION
                    atlas[address + 5u] = vec4(0.5 * sum, max(weightSum, float(end - first) * 1e-9));
#endif
                    vec3 limited;
                    float gain;
                    updateEstimate(address, raw, limited, gain);
                    filtered = atlas[address].rgb;
#endif
                    next = pow(max(filtered, vec3(0)), vec3(0.2));
#ifdef EA_HISTORY_CAUSE
                    vec3 standard = updateControls(address, raw);
                    if ((plan[2u * slots + probe] & 256u) != 0u) next = standard;
#endif
""",
    )
