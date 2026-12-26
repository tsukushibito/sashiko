// Serialize a whole observation: all components use the same sample order and
// weight. The owner releases the texel before any lane takes the retry edge.
void adgiObserve(uint address, vec3 sampleValue, uint channels, uint cap) {
  const uint busy = 0x80000000u;
  bool finished = false;
  while (!finished) {
    uint count = atomicAdd(state[address], 0u);
    if ((count & busy) == 0u && atomicCompSwap(state[address], count, count | busy) == count) {
      memoryBarrierBuffer();
      count = min(count, cap);
      float weight = 1. / float(count + 1u);
      for (uint c = 0u; c < channels; ++c) {
        uint word = address + 1u + c;
        state[word] = floatBitsToUint(mix(uintBitsToFloat(state[word]), sampleValue[c], weight));
      }
      memoryBarrierBuffer();
      atomicExchange(state[address], min(count + 1u, cap));
      finished = true;
    }
  }
}
void adgiStoreLight(uint address, vec3 light, uint cap) {
  adgiObserve(address, light, 3u, cap);
}
void adgiStoreDistance(uint address, float distanceInCells, uint cap) {
  adgiObserve(address, vec3(distanceInCells, distanceInCells * distanceInCells, 0.), 2u, cap);
}
