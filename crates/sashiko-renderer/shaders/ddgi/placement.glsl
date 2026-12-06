// Rows 0..2 describe immutable cell tables, 3..27 retain panel geometry,
// then each physical slot owns a proposal and a four-word scheduling record.
uint proposal(uint slot) { return 28u + 2u * slot; }
ivec3 corner(uint i) { return ivec3(i & 1u, (i >> 1u) & 1u, i >> 2u); }
ivec3 logicalCoord(uint slot) {
  uvec3 s = gridSize();
  uvec3 p = uvec3(slot % s.x, (slot / s.x) % s.y, (slot / (s.x * s.y)) % s.z);
  return ivec3((p + s - ring(slot / levelSize())) % s);
}
bool inGrid(ivec3 p) {
  return all(greaterThanEqual(p, ivec3(0))) &&
         all(lessThan(p, ivec3(gridSize())));
}
