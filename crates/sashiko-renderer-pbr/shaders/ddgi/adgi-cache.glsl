// Read only after the tracing dispatches have completed.
vec3 adgiLight(uint address) {
  return uintBitsToFloat(uvec3(state[address+1u], state[address+2u], state[address+3u]));
}
vec2 adgiMoments(uint address) {
  return uintBitsToFloat(uvec2(state[address+1u], state[address+2u]));
}
