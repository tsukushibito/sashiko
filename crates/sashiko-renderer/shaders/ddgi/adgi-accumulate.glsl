// All accesses to a destination word in a tracing dispatch are atomic.
void adgiStoreLight(uint address, vec3 value, uint cap) {
  uint expected = atomicAdd(state[address], 0u);
  for (;;) {
    uint next = adgiUpdateLight(expected, value, cap);
    uint old = atomicCompSwap(state[address], expected, next);
    if (old == expected)
      return;
    expected = old;
  }
}
void adgiStoreDistance(uint address, float distanceInCells, uint cap) {
  uint expected = atomicAdd(state[address], 0u);
  for (;;) {
    uint next = adgiUpdateMoments(expected, distanceInCells, cap);
    uint old = atomicCompSwap(state[address], expected, next);
    if (old == expected)
      return;
    expected = old;
  }
}
