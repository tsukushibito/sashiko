// The first two records belong to the near/far reductions respectively.
// An epoch invalidates observation counts without touching the irradiance atlas.
const uint controlWords = DDGI_CONTROL_WORDS;
const uint headerWords = 2u * controlWords;
uint observation(uint probe) { return headerWords + DDGI_OBSERVATION_WORDS * probe; }
uint control(uint probe) { return min(probe / levelSize(), 1u) * controlWords; }

float coefficientOfVariation(vec3 sampleValue, vec3 previous, vec3 filtered) {
    const vec3 luminance = vec3(0.2126, 0.7152, 0.0722);
    float meanValue = dot(filtered, luminance);
    vec3 variance = (sampleValue - previous) * (sampleValue - filtered);
    return meanValue <= 1.0 / 1024.0 ? 0.0 : sqrt(max(0.0, dot(variance, luminance))) / meanValue;
}
