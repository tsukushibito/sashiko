// Same linear RGBA8 footprint as the raster mask. The projection is in
// world XZ, with V decreasing along +Z. Header and ranges: ddgi/window/wet.rs.
layout(std430, binding = 5) readonly buffer WetSurfaces {
    uvec4 wetGrid;    // width, height, first ground triangle, exclusive end
    vec4 wetPatch;    // center, reciprocal size
    vec2 wetScale;    // saturated / dry, pool / saturated
    uint wetGroups;
    uint wetEnabled;
    uint wetData[];   // (begin, end, reflectance) per group, then RGBA8
};

vec2 wetTexel(uvec2 p, uint offset) {
    return unpackUnorm4x8(wetData[offset + p.y * wetGrid.x + p.x]).rg;
}

float wetReflectance(uint face, vec3 point) {
    uint words = uint(wetData.length());
    if (wetEnabled == 0u || wetGroups > words / 3u)
        return 1.;
    if (face < wetGrid.z || face >= wetGrid.w) {
        for (uint i = 0u; i < wetGroups; ++i) {
            uint b = 3u * i;
            if (face >= wetData[b] && face < wetData[b+1u])
                return uintBitsToFloat(wetData[b+2u]);
        }
        return 1.;
    }
    uint offset = 3u * wetGroups;
    uvec2 size = wetGrid.xy;
    vec2 uv = 0.5 + (point.xz - wetPatch.xy) * wetPatch.zw;
    if (any(equal(size, uvec2(0))) || any(greaterThan(size, uvec2(4096))) ||
        size.x * size.y > words - offset ||
        !all(greaterThanEqual(uv, vec2(0))) || !all(lessThanEqual(uv, vec2(1))))
        return 1.;
    vec2 st = clamp(uv * vec2(size) - 0.5, vec2(0), vec2(size - 1u));
    uvec2 lo = uvec2(st), hi = min(lo + 1u, size - 1u);
    vec2 t = fract(st);
    vec2 mask = mix(mix(wetTexel(lo, offset), wetTexel(uvec2(hi.x, lo.y), offset), t.x),
                    mix(wetTexel(uvec2(lo.x, hi.y), offset), wetTexel(hi, offset), t.x), t.y);
    return mix(mix(1., wetScale.x, mask.x), wetScale.x * wetScale.y, mask.y);
}
