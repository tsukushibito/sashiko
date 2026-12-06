// ADGI sections 4.5–4.7 and appendix B. The upper six bits count samples;
// RGB uses floor quantization and distance moments use round-to-nearest.
// Distance and squared distance enter in units of the cell diagonal and its square.
vec3 adgiDecodeLight(uint word) {
  vec3 q = vec3(word & 511u, (word >> 9u) & 511u, (word >> 18u) & 255u);
  return (exp(q * (5. / vec3(511., 511., 255.))) - 1.) / 15.;
}
uvec3 adgiLightCodes(vec3 light) {
  vec3 compressed = clamp(log(1. + 15. * max(light, vec3(0))) / 5., 0., 1.);
  return uvec3(compressed * vec3(511., 511., 255.));
}
uint adgiUpdateLight(uint word, vec3 sampleValue, uint cap) {
  uint count = min(word >> 26u, cap);
  vec3 previous = adgiDecodeLight(word);
  uvec3 next = adgiLightCodes(mix(previous, sampleValue, 1. / float(count + 1u)));
  // exp/log roundoff at an existing bin edge must not move a stationary
  // component down one code when the new observation is brighter.
  uvec3 old = uvec3(word & 511u, (word >> 9u) & 511u, (word >> 18u) & 255u);
  next = mix(next, max(next, old), greaterThanEqual(sampleValue, previous));
  return next.r | (next.g << 9u) | (next.b << 18u) | (min(count + 1u, cap) << 26u);
}
vec2 adgiDecodeMoments(uint word) {
  vec2 q = vec2(word & 8191u, (word >> 13u) & 8191u);
  return (exp(q * (vec2(5., 8.) / 8191.)) - 1.) / vec2(15., 20.);
}
uint adgiUpdateMoments(uint word, float distanceInCells, uint cap) {
  uint count = min(word >> 26u, cap);
  vec2 next = mix(adgiDecodeMoments(word), vec2(distanceInCells, distanceInCells * distanceInCells),
                  1. / float(count + 1u));
  vec2 compressed = clamp(log(1. + vec2(15., 20.) * next) / vec2(5., 8.), 0., 1.);
  uvec2 q = uvec2(floor(compressed * 8191. + .5));
  return q.x | (q.y << 13u) | (min(count + 1u, cap) << 26u);
}
