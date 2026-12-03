// Each lane owns one disjoint stratum of physical slots in its cascade. This
// permits many parallel position chains without competing atlas writers.
uint nearBudget(uint total) { return clamp(plan[uint(plan.length()) - 177u + 160u], 1u, total); }
uint stratumFirst(uint lane, uint total) {
    uint near = nearBudget(total);
    return lane < near ? lane : levelSize() + lane - near;
}
uint stratumStride(uint lane, uint total) {
    uint near = nearBudget(total);
    return lane < near ? near : max(total - near, 1u);
}
uint stratumCount(uint lane, uint total) {
    uint first = stratumFirst(lane, total) % levelSize();
    return 1u + (levelSize() - 1u - first) / stratumStride(lane, total);
}
uint pilotProbe(uint lane, uint total) {
    return stratumFirst(lane, total) +
           ((frame.x / 2u) % stratumCount(lane, total)) * stratumStride(lane, total);
}
mat4 clipFromWorld() {
    uint key = uint(plan.length()) - 177u;
    mat4 view;
    for (uint i = 0u; i < 16u; i++)
        view[i / 4u][i % 4u] = uintBitsToFloat(plan[key + 143u + i]);
    return view;
}
float cameraPriority(vec3 position, mat4 view) {
    vec4 clip = view * vec4(position, 1.);
    vec3 ndc = clip.xyz / max(abs(clip.w), 1e-5);
    if (clip.w <= 0. || ndc.z < -0.2 || ndc.z > 1.4)
        return 0.05;
    return mix(1., 0.05, smoothstep(1., 1.4, max(abs(ndc.x), abs(ndc.y))));
}
bool pilotVisible(uint probe, uint lane, uint total) {
    // A sparse paired sweep also reaches offscreen indirect emitters and
    // guarantees coverage for the per-level variability test.
    return cameraPriority(gridPosition(probe), clipFromWorld()) > 0.05 ||
           ((frame.x / 2u / stratumCount(lane, total)) & 7u) == 0u;
}
uint octantBase(uint slots, uint probe, uint octant) {
    return headerWords + 3u * slots + (probe * 8u + octant) * 4u;
}
uint chainBase(uint slots, uint lane) { return headerWords + 35u * slots + 3u * lane; }
bool validAdaptive(uint slots, uint total) {
    if (uint(plan.length()) < 177u || total == 0u || slots > 65535u)
        return false;
    uint near = nearBudget(total);
    return slots == levelSize() * clamp(frame.w, 1u, 2u) && near <= levelSize() &&
           (total == near || (frame.w == 2u && total - near <= levelSize())) &&
           chainBase(slots, total) <= uint(state.length());
}
uint chosenProbe(uint slots, uint lane, uint total) {
    uint index = min(state[chainBase(slots, lane) + 2u], stratumCount(lane, total) - 1u);
    return stratumFirst(lane, total) + index * stratumStride(lane, total);
}
float targetWeight(uint slots, uint probe, uint octant, bool dynamic) {
    uint at = octantBase(slots, probe, octant);
    float surface = clamp(uintBitsToFloat(state[at + 2u]), 0.0, 1.0);
    float change = clamp(uintBitsToFloat(state[at + 3u]), 0.0, 1.0);
    // The floor preserves support outside frequently sampled directions.
    return (0.0625 + surface) * (dynamic ? 0.03125 + change : 1.0);
}
vec3 octantDirection(uint octant, float a, float b) {
    float z = a, angle = b * 1.57079632679;
    vec3 d = vec3(sqrt(max(0., 1. - z * z)) * vec2(cos(angle), sin(angle)), z);
    return d * vec3((octant & 1u) == 0u ? 1. : -1., (octant & 2u) == 0u ? 1. : -1.,
                    (octant & 4u) == 0u ? 1. : -1.);
}
