#include "layout.glsl"
#ifndef DDGI_WGSL
#define DDGI_OUTPUT writeonly
#define DDGI_UNIFORM(v) (v)
#else
#define DDGI_OUTPUT
// Broadcast a group decision before entering branches containing barriers.
// build_ddgi.py lowers the shared read to WGSL workgroupUniformLoad.
shared uint ddgiDecision;
uint ddgiUniform(uint value) {
    if (gl_LocalInvocationIndex == 0u) ddgiDecision = value;
    barrier();
    uint result = ddgiDecision;
    barrier();
    return result;
}
#define DDGI_UNIFORM(v) ddgiUniform(v)
// WGSL has no isnan/isinf builtins. Test the IEEE-754 exponent and
// mantissa as integers, preserving the scalar/vector GLSL overloads.
bool infiniteBits(float x) { return (floatBitsToUint(x) & 0x7fffffffu) == 0x7f800000u; }
bvec3 infiniteBits(vec3 v) { return equal(floatBitsToUint(v) & 0x7fffffffu, uvec3(0x7f800000u)); }
bvec4 infiniteBits(vec4 v) { return equal(floatBitsToUint(v) & 0x7fffffffu, uvec4(0x7f800000u)); }
bvec3 nanBits(vec3 v) { return greaterThan(floatBitsToUint(v) & 0x7fffffffu, uvec3(0x7f800000u)); }
bvec4 nanBits(vec4 v) { return greaterThan(floatBitsToUint(v) & 0x7fffffffu, uvec4(0x7f800000u)); }
#define isinf infiniteBits
#define isnan nanBits
#endif
struct Panel {
    vec4 center;
    vec4 u;
    vec4 v;
    vec4 radiance;
};
#ifndef DDGI_FRAME_BINDING
#define DDGI_FRAME_BINDING 1
#endif
#ifdef TRACKED
layout(std430, binding = DDGI_FRAME_BINDING) readonly buffer Frame {
#else
layout(std140, binding = DDGI_FRAME_BINDING) uniform Frame {
#endif
    uvec4 frame;
    vec4 originBias;
    vec4 stepLimit;
    uvec4 counts;
    vec4 sky;
    Panel panels[DDGI_MAX_PANELS];
    vec4 sunDirection;
    vec4 sunLuxCount; // w holds the punctual count as uint bits, records descend from slot 7
    vec4 farOriginBias;
    vec4 farStepLimit;
    uvec4 nearRing, farRing;
#ifdef TRACKED
    uint plan[];
#endif
};
vec3 hitAmbient() { return sky.w == 0. ? sky.rgb : vec3(0); }
// Analytic panels can also report no triangle. Only a full-length miss sees sky.
vec3 skyMiss(vec3 d, float t, float limit) {
    return sky.w > 0. && d.y > 0. && t == limit ? sky.rgb : vec3(0);
}
uvec3 gridSize() { return clamp(counts.xyz, uvec3(2), uvec3(256)); }
uint panelCount() { return min(counts.w, DDGI_MAX_PANELS); }
uint levelSize() {
    uvec3 s = gridSize();
    return s.x * s.y * s.z;
}
vec4 levelOrigin(uint level) { return level == 0u ? originBias : farOriginBias; }
vec4 levelStep(uint level) { return level == 0u ? stepLimit : farStepLimit; }
uvec3 ring(uint level) { return (level == 0u ? nearRing : farRing).xyz % gridSize(); }
uint physicalSlot(uvec3 logical, uint level) {
    uvec3 s = gridSize();
    if (frame.w == 0u)
        return logical.x + s.x * (logical.y + s.y * logical.z);
    uvec3 p = (logical + ring(level)) % s;
    return level * levelSize() + p.x + s.x * (p.y + s.y * p.z);
}
vec3 gridPosition(uint slot) {
    uint level = slot / levelSize();
    uvec3 s = gridSize();
    uvec3 p = uvec3(slot % s.x, (slot / s.x) % s.y, (slot / (s.x * s.y)) % s.z);
    return levelOrigin(level).xyz + levelStep(level).xyz * vec3((p + s - ring(level)) % s);
}
bool validGrid() {
    return all(greaterThan(stepLimit, vec4(0))) && !any(isinf(stepLimit)) && originBias.w > 0 &&
           !any(isnan(originBias)) && !any(isinf(originBias)) && stepLimit.w > originBias.w * 0.004;
}
