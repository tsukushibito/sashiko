// Equations and constants from Barre-Brisebois et al., Ray Tracing Gems
// chapter 25, listing "MultiscaleMeanEstimator". State and samples are linear RGB.
const vec3 estimatorWeights = vec3(0.299, 0.587, 0.114);
void updateEstimate(uint addr, vec3 observation, out vec3 limited, out float gain) {
    vec4 previous = atlas[addr];
    vec4 recent = atlas[addr + 1u]; // short RGB mean and smoothed inconsistency
    vec4 spread = atlas[addr + 2u]; // RGB variance and blend reduction
    vec3 dev = sqrt(max(spread.rgb, vec3(1e-5)));
    limited = observation - max(vec3(0), observation - (0.1 + recent.rgb + 8. * dev));
    vec3 residual = limited - recent.rgb;
    recent.rgb = mix(recent.rgb, limited, 0.08);
    spread.rgb = mix(spread.rgb, residual * (limited - recent.rgb), 0.04);
    dev = sqrt(max(spread.rgb, vec3(1e-5)));
    float disagreement = dot(estimatorWeights, abs(previous.rgb - recent.rgb) / dev);
    recent.w = mix(recent.w, disagreement, 0.08);
    float target = clamp(dot(estimatorWeights, 0.5 * recent.rgb / dev), 1. / 32., 1.);
    float catchUp = smoothstep(0., 1., disagreement * max(0.02, recent.w - 0.2));
    gain = clamp(clamp(catchUp, 1. / 256., 1.) * spread.w, 0., 1.);
    spread.w = mix(spread.w, target, 0.1);
    atlas[addr] = vec4(mix(previous.rgb, limited, gain), gain);
    atlas[addr + 1u] = recent;
    atlas[addr + 2u] = spread;
    atlas[addr + 3u] = vec4(observation, float(frame.x + 1u));
}
#if EA_BINS == 1
shared vec3 probeLimitRatio;
shared float probeGain;
void updateProbe(uint addr, uint first, uint end, bool accepted) {
    vec3 sum = vec3(0);
    float weight = 0.;
    for (uint i = first; i < end; ++i) {
        if (rayDirection[i].w < 0.) continue;
        sum += rayLight[i].w * rayLight[i].rgb;
        weight += rayLight[i].w;
    }
    probeGain = 0.;
    probeLimitRatio = vec3(1);
    if (!accepted || weight <= 0.) return;
    vec3 raw = 0.5 * sum / weight, limited;
    updateEstimate(addr, raw, limited, probeGain);
    for (int c = 0; c < 3; ++c)
        if (raw[c] > 0.) probeLimitRatio[c] = limited[c] / raw[c];
}
#endif
