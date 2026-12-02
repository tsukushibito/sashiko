struct Panel {
    vec4 center;
    vec4 u;
    vec4 v;
    vec4 radiance;
};
layout(std140, binding = 1) uniform Frame {
    uvec4 frame;
    vec4 originBias;
    vec4 stepLimit;
    uvec4 counts;
    vec4 sky;
    Panel panels[8];
};
uvec3 gridSize() { return clamp(counts.xyz, uvec3(2), uvec3(256)); }
uint panelCount() { return min(counts.w, 8u); }
vec3 gridPosition(uint probe) {
    uvec3 s = gridSize();
    return originBias.xyz +
           stepLimit.xyz * vec3(probe % s.x, (probe / s.x) % s.y, probe / (s.x * s.y));
}
bool validGrid() {
    return all(greaterThan(stepLimit, vec4(0))) && !any(isinf(stepLimit)) && originBias.w > 0 &&
           !any(isnan(originBias)) && !any(isinf(originBias)) && stepLimit.w > originBias.w * 0.004;
}
