// Private atlas tail, three vec4s per probe. Only the blend pass binds the tail.
// All lanes have loaded the same ray batch before lane zero estimates the gain.
shared float observationGain;
void estimateGain(uint probe, uint slots, uint first, uint end, bool accepted) {
    uint stats = slots * probeStride + 3u * probe;
    vec4 recent = atlas[stats];
    vec3 variance = atlas[stats + 1u].rgb;
    vec3 slow = atlas[stats + 2u].rgb;
    observationGain = 0.03;
    vec3 sum = vec3(0);
    float weight = 0.;
    for (uint r = first; r < end; ++r) {
        if (rayDirection[r].w < 0.) continue;
        sum += rayLight[r].rgb * rayLight[r].w;
        weight += rayLight[r].w;
    }
    if (!accepted || weight <= 0.) return;
    vec3 sampleRGB = pow(max(0.5 * sum / weight, vec3(0)), vec3(0.2));
    if (recent.w == 0.) {
        recent.rgb = sampleRGB;
        variance = vec3(0);
        slow = sampleRGB;
    }
    const float shortGain = 0.125;
    vec3 diff = sampleRGB - recent.rgb;
    recent.rgb += shortGain * diff;
    variance = (1. - shortGain) * (variance + shortGain * diff * diff);
    // Standard error of the short EMA under independent observations, with
    // an absolute floor in gamma-5 space for nearly black, low-variance bins.
    vec3 error = sqrt(variance * (shortGain / (2. - shortGain)) + vec3(0.0001));
    vec3 drift = abs(recent.rgb - slow) / error;
    float gain = mix(1. / 192., 0.35, smoothstep(1., 3., maximum(drift)));
    slow = mix(slow, sampleRGB, gain);
    observationGain = gain;
    atlas[stats] = vec4(recent.rgb, 1);
    atlas[stats + 1u] = vec4(variance, gain);
    atlas[stats + 2u] = vec4(slow, 0);
}
