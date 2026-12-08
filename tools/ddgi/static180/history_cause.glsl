
// Shadow histories consume the same accepted RGB as the persistent estimator.
// Controls 0..4 store gamma-encoded RGB. Control 5 stores linear RGB.
vec3 updateControls(uint addr, vec3 raw) {
    vec3 sampleValue = pow(raw, vec3(0.2));
    vec3 standard = vec3(0);
    for (uint i = 0u; i < 6u; ++i) {
        vec3 previous = atlas[addr + 5u + i].rgb;
        float keep = dot(previous, previous) == 0. ? 0. : 0.97;
        vec3 next;
        if (i == 5u) {
            next = previous + (raw - previous) * (1. - keep);
        } else {
            vec3 delta = sampleValue - previous;
            if (i != 1u && i != 3u && maximum(-delta) > 0.25)
                keep = max(0., keep - 0.75);
            if (i != 1u && i != 2u && dot(delta, vec3(.2126, .7152, .0722)) > 0.1)
                delta *= 0.25;
            vec3 stepValue = delta * (1. - keep);
            if (i != 1u && i != 4u && maximum(sampleValue) < maximum(previous))
                stepValue = sign(delta) * min(abs(delta), max(abs(stepValue), vec3(1. / 1024.)));
            next = previous + stepValue;
        }
        atlas[addr + 5u + i] = vec4(next, 0);
        if (i == 0u) standard = next;
    }
    return standard;
}
