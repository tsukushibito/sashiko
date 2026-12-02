// Fixed Lucy volume, world metres, Y up. Store irradiance / pi in linear RGB.
const uint raysPerProbe = 64u;
const uint bins = 54u; // Six cube faces, each with corners, edge midpoints and centre.
const float surfaceBias = 0.025;
const vec3 origin = vec3(-1, 0, -1) + vec3(surfaceBias);
const float spacing = (2.0 - 2.0 * surfaceBias) / 7.0;
struct Texel {
    vec4 indirect;
    vec4 moments;
};
struct Ray {
    vec4 directionDistance;
    vec4 indirect; // RGB radiance and solid angle relative to an equal-area ray.
};

vec3 gridPosition(uint probe) {
    return origin + spacing * vec3(probe % 8u, (probe / 8u) % 8u, probe / 64u);
}
vec3 faceDirection(uint bin) {
    uint face = bin / 9u;
    vec2 uv = vec2(bin % 3u, (bin / 3u) % 3u) - 1.0;
    float s = (face % 2u == 0u) ? 1.0 : -1.0;
    return normalize(face < 2u ? vec3(s, uv) : face < 4u ? vec3(uv.x, s, uv.y) : vec3(uv, s));
}
void faceWeights(vec3 n, out uvec4 indices, out vec4 weights) {
    vec3 a = abs(n);
    uint axis = a.x >= max(a.y, a.z) ? 0u : a.y >= a.z ? 1u : 2u;
    uint face = 2u * axis + uint(n[axis] < 0.0);
    vec2 uv = (axis == 0u ? n.yz : axis == 1u ? n.xz : n.xy) / max(a[axis], 1e-8);
    vec2 p = clamp(uv + 1.0, 0.0, 2.0);
    uvec2 base = min(uvec2(p), uvec2(1));
    vec2 f = p - base;
    indices = (face * 9u + base.y * 3u + base.x) + uvec4(0, 1, 3, 4);
    weights = vec4((1 - f.x) * (1 - f.y), f.x * (1 - f.y), (1 - f.x) * f.y, f.x * f.y);
}
