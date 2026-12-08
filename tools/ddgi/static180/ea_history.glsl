// Equations and constants from Barre-Brisebois et al., Ray Tracing Gems
// chapter 25, listing "MultiscaleMeanEstimator". State and samples are linear RGB.
const vec3 estimatorWeights = vec3(0.299, 0.587, 0.114);
#ifdef EA_NORMALIZATION
#define EA_PERSISTENT_AUDIT
#endif
#ifdef EA_PERSISTENT_AUDIT
#define EA_PERSISTENT
#endif
#if defined(EA_PERSISTENT) || defined(EA_SHORT_RELAXED) || defined(EA_SHORT)
#define EA_SHORT_DISPLAY
#define EA_RATIO
#endif
void updateEstimate(uint addr, vec3 observation, out vec3 limited, out float gain) {
    vec4 previous = atlas[addr];
    vec4 recent = atlas[addr + 1u]; // short RGB mean and smoothed inconsistency
    vec4 spread = atlas[addr + 2u]; // RGB variance and blend reduction
    vec3 dev = sqrt(max(spread.rgb, vec3(1e-5)));
    limited = observation - max(vec3(0), observation - (0.1 + recent.rgb + 8. * dev));
    vec3 residual = limited - recent.rgb;
    recent.rgb = mix(recent.rgb, limited, 0.08);
    spread.rgb = mix(spread.rgb, residual * (limited - recent.rgb), 0.04);
#ifdef EA_RATIO
    vec4 monitor = atlas[addr + 3u]; // stable observations, change streak, wakes, timestamp
    vec4 slow = atlas[addr + 4u]; // observation-only mean and peak applied gain for audit
    slow.rgb = mix(slow.rgb, limited, 0.02);
    float noise = max(dot(estimatorWeights, spread.rgb), 1e-12);
    vec3 difference = recent.rgb - previous.rgb;
    float signal = dot(estimatorWeights, difference * difference);
    float targetGain = signal / (signal + noise);
    vec3 trend = recent.rgb - slow.rgb;
    float trendPower = dot(estimatorWeights, trend * trend);
    const float stableLimit = 64.;
    bool held = monitor.x >= stableLimit;
    // While tracking, the displayed estimate cannot keep its own detector active.
    // When held, a persistent offset can also wake a slow or previously missed change.
    float evidence = held ? max(trendPower, signal) : trendPower;
#ifdef EA_SHORT_RELAXED
    float threshold = held ? 0.16 : 0.64;
#else
    float threshold = 0.64;
#endif
    bool change;
#ifdef EA_PERSISTENT_AUDIT
    float reason = 0.;
#endif
#ifdef EA_PERSISTENT
    if (held) {
        float drift = dot(estimatorWeights, difference) * inversesqrt(noise);
        float direction = abs(drift) >= 0.25 ? sign(drift) : 0.;
        monitor.y = direction * (1. + max(0., direction * monitor.y));
        change = signal >= 1.44 * noise || abs(monitor.y) >= 12.;
#ifdef EA_PERSISTENT_AUDIT
        reason = (signal >= 1.44 * noise ? 1. : 0.) + (abs(monitor.y) >= 12. ? 2. : 0.);
#endif
        if (change) monitor.y = 0.;
    } else
#endif
    {
        monitor.y = evidence >= threshold * noise ? min(4., monitor.y + 1.) : 0.;
        change = monitor.y >= 4.;
    }
    if (change) {
        monitor.z += held ? 1. : 0.;
        recent.w = max(previous.w, targetGain);
        monitor.x = 0.;
    } else if (!held && trendPower <= 0.16 * noise) {
        monitor.x = min(stableLimit, monitor.x + 1.);
    }
    float t = monitor.x / stableLimit;
    gain = recent.w * (1. - t * t);
    spread.w = targetGain;
    atlas[addr + 3u] = vec4(monitor.xyz, float(frame.x + 1u));
    atlas[addr + 4u] = vec4(slow.rgb, max(slow.w, gain));
#ifdef EA_PERSISTENT_AUDIT
    // Read-only telemetry replaces the peak gain and target gain audit channels.
    atlas[addr + 4u].w = dot(observation, vec3(.2126, .7152, .0722));
    spread.w = !held && change ? 4. : reason;
#endif
#else
    dev = sqrt(max(spread.rgb, vec3(1e-5)));
    float disagreement = dot(estimatorWeights, abs(previous.rgb - recent.rgb) / dev);
    recent.w = mix(recent.w, disagreement, 0.08);
    float target = clamp(dot(estimatorWeights, 0.5 * recent.rgb / dev), 1. / 32., 1.);
    float catchUp = smoothstep(0., 1., disagreement * max(0.02, recent.w - 0.2));
    gain = clamp(clamp(catchUp, 1. / 256., 1.) * spread.w, 0., 1.);
    spread.w = mix(spread.w, target, 0.1);
#ifdef EA_HOLD
    // This experiment repurposes the raw-observation audit record. Count
    // accepted estimates, so skipped rays/texels do not advance confidence.
    vec4 monitor = atlas[addr + 3u];
    float drift = dot(estimatorWeights, abs(previous.rgb - recent.rgb) /
                      sqrt(max(spread.rgb, vec3(1e-12))));
    const float holdAge = 96.;
    bool held = monitor.x >= holdAge;
    monitor.y = drift >= 0.8 ? min(4., monitor.y + 1.) : 0.;
    if (monitor.y >= 4.) {
        monitor.z += held ? 1. : 0.;
        monitor.x = 0.;
        gain = max(gain, 0.2);
    } else if (!held) {
        monitor.x = clamp(monitor.x + (drift <= 0.4 ? 1. : -4.), 0., holdAge);
    }
    gain *= 1. - smoothstep(32., holdAge, monitor.x);
    atlas[addr + 3u] = vec4(monitor.xyz, float(frame.x + 1u));
#else
    atlas[addr + 3u] = vec4(observation, float(frame.x + 1u));
#endif
#endif
#ifdef EA_SHORT_DISPLAY
    atlas[addr] = vec4(mix(previous.rgb, recent.rgb, gain), gain);
#else
    atlas[addr] = vec4(mix(previous.rgb, limited, gain), gain);
#endif
    atlas[addr + 1u] = recent;
    atlas[addr + 2u] = spread;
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
