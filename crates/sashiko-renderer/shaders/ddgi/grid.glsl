#include "layout.glsl"
// Per-probe FP32 update storage. Both tiles include a one-texel folded border.
#if defined(SDF) && defined(REGIONAL)
const uint raysPerProbe = DDGI_SDF_REGIONAL_RAYS;
#else
const uint raysPerProbe = DDGI_RAYS_PER_PROBE;
#endif
const uint fixedRayCount = 32u;
const uint lightInterior = 6u, distanceInterior = 14u;
const uint distanceBase = 64u, metadata = 320u, probeStride = DDGI_PROBE_TEXELS;
struct Ray {
    vec4 directionDistance;
    vec4 indirect; // Incident radiance and inverse relative sampling density.
};
vec2 nonzeroSign(vec2 v) { return mix(vec2(-1), vec2(1), greaterThanEqual(v, vec2(0))); }
vec2 octEncode(vec3 n) {
    n /= max(dot(abs(n), vec3(1)), 1e-10);
    return n.z < 0. ? (1. - abs(n.yx)) * nonzeroSign(n.xy) : n.xy;
}
vec3 octDecode(vec2 uv) {
    vec3 n = vec3(uv, 1. - abs(uv.x) - abs(uv.y));
    if (n.z < 0.)
        n.xy = (1. - abs(n.yx)) * nonzeroSign(n.xy);
    return normalize(n);
}
vec3 texelDirection(uint index, uint size) {
    return octDecode((vec2(index % size, index / size) + 0.5) * (2. / float(size)) - 1.);
}
uint interiorIndex(uint index, uint size) {
    return (index / size + 1u) * (size + 2u) + index % size + 1u;
}
// Map a border pixel to the adjacent octahedron face, including the four poles.
uint foldedIndex(uvec2 p, uint size) {
    uint last = size + 1u;
    bool xBorder = p.x == 0u || p.x == last, yBorder = p.y == 0u || p.y == last;
    if (xBorder && yBorder)
        p = clamp(last - p, uvec2(1), uvec2(size));
    else if (xBorder)
        p = uvec2(clamp(p.x, 1u, size), last - p.y);
    else if (yBorder)
        p = uvec2(last - p.x, clamp(p.y, 1u, size));
    return p.x + (size + 2u) * p.y;
}
void octWeights(vec3 n, uint size, out uvec4 ids, out vec4 weights) {
    vec2 p = (octEncode(n) * 0.5 + 0.5) * float(size) + 0.5;
    uvec2 lo = uvec2(p);
    vec2 f = fract(p);
    uint stride = size + 2u;
    ids = lo.x + stride * lo.y + uvec4(0u, 1u, stride, stride + 1u);
    weights = vec4((1. - f.x) * (1. - f.y), f.x * (1. - f.y), (1. - f.x) * f.y, f.x * f.y);
}
