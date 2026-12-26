// A bounded, stateless lattice. Integer mixing avoids time seeds and backend
// differences in large trigonometric arguments. No dependent texture reads.
float lattice(float2 cell) {
    uint2 p = asuint(cell + 65536.0);
    uint h = p.x * 0x9e3779b9u + p.y * 0x85ebca6bu;
    h = (h ^ (h >> 16)) * 0x7feb352du;
    h = (h ^ (h >> 15)) * 0x846ca68bu;
    return float((h ^ (h >> 16)) >> 8) * (1.0 / 16777216.0) - 0.5;
}

float grain(float2 p) {
    float2 c = floor(p);
    float2 f = frac(p);
    f = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(lattice(c), lattice(c + float2(1, 0)), f.x),
                lerp(lattice(c + float2(0, 1)), lattice(c + 1), f.x), f.y);
}

float2 turn(float2 p) {
    return float2(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y);
}
