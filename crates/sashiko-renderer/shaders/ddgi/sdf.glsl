// SDF1. The material prefix, packed grids and pose table share one SSBO.
// Integer addresses are 16-byte rows unless explicitly expressed in words.
// Distances are in metres. The rigid transform preserves the ray parameter.
bool sdfUnknown = false;
mat3 sdfNormal;
#ifdef DDGI_METRICS
uint sdfSteps, sdfTests, sdfFailures;
#endif
void sdfIncomplete() {
    sdfUnknown = true;
#ifdef DDGI_METRICS
    sdfFailures++;
#endif
}

// Rotate the dominant ray component onto Z. Preserve the tie order and
// evaluate shared edges with identical products in reverse order.
vec3 alignAxis(vec3 v, bvec2 turn) {
    return turn.x ? v.yzx : turn.y ? v.zxy : v;
}
float sdfTriangle(vec3 p, bvec2 turn, vec2 s, float dz, vec3 a, vec3 b, vec3 c) {
    a = alignAxis(a-p, turn);
    b = alignAxis(b-p, turn);
    c = alignAxis(c-p, turn);
    vec2 u = a.xy - s * a.z;
    vec2 v = b.xy - s * b.z;
    vec2 w = c.xy - s * c.z;
    precise vec3 bary = vec3(v.x*w.y - v.y*w.x, w.x*u.y - w.y*u.x, u.x*v.y - u.y*v.x);
    float det = bary.x + bary.y + bary.z;
    if (det == 0. || (any(lessThan(bary,vec3(0))) && any(greaterThan(bary,vec3(0))))) return -1.;
    return dot(bary,vec3(a.z,b.z,c.z)) / (det*dz);
}

// Shadow queries only need one blocker. Surface and placement queries
// need the closest face across every field.
int sdfTrace(vec3 origin, vec3 direction, float limit, float epsilon, bool anyHit, out float best) {
    best = limit;
    int found = -1;
    uint size = uint(scene.length());
    if (size < 6u) { sdfIncomplete(); return -1; }
    uvec4 footer = floatBitsToUint(scene[size - 1u]);
    if (footer.x == 0u || footer.x > 64u || size <= 4u*footer.x ||
        footer.y > size/2u || footer.z != 0x31464453u) { sdfIncomplete(); return -1; }
    uint table = size - 1u - 4u*footer.x;
    for (uint instance = 0u; instance < footer.x; ++instance) {
        uint row = table + 4u*instance;
        uvec4 h = floatBitsToUint(scene[row]);
        vec4 r0 = scene[row+1u], r1 = scene[row+2u], r2 = scene[row+3u];
        if (r0.xyz == vec3(0)) continue;
        mat3 axes = mat3(r0.xyz,r1.xyz,r2.xyz);
        vec3 p = origin*axes + vec3(r0.w,r1.w,r2.w);
        vec3 d = direction*axes;
        if (h.x >= size-3u || h.z >= size || h.w >= size || h.y >= footer.y) {
            sdfIncomplete(); return -1;
        }
        vec4 grid = scene[h.x+1u];
        uvec4 dims = floatBitsToUint(scene[h.x+2u]);
        float width = grid.w;
        vec3 start = (p-grid.xyz)/width;
        if (!(width > 0.) || any(isnan(start)) || any(isinf(start)) ||
            any(isnan(d)) || any(isinf(d)) || any(equal(dims.xyz,uvec3(0))) ||
            any(greaterThan(dims.xyz,uvec3(4096))) || dims.w > footer.y-h.y) {
            sdfIncomplete(); return -1;
        }
        vec3 inv = vec3(width) / mix(d,vec3(1e-25),equal(d,vec3(0)));
        vec3 nearT = -start*inv, farT = (vec3(dims.xyz)-start)*inv;
        vec3 first = min(nearT,farT), last = max(nearT,farT);
        float t = max(epsilon,max(first.x,max(first.y,first.z)));
        float stop = min(best,min(last.x,min(last.y,last.z)));
        if (t >= stop) continue;
        vec3 ad = abs(d);
        bvec2 turn = bvec2(ad.x > ad.y && ad.x > ad.z, ad.y >= ad.x && ad.y > ad.z);
        vec3 aligned = alignAxis(d, turn);
        vec2 shear = aligned.xy / aligned.z;
        float norm2 = dot(d, d);
        // Each coarse cell may contain four intervals per axis.
        uint budget = 4u * (4u + dims.x + dims.y + dims.z);
        for (; t < stop; ) {
            if (budget-- == 0u) { sdfIncomplete(); return -1; }
#ifdef DDGI_METRICS
            sdfSteps++;
#endif
            vec3 q = clamp(start + d*(t/width),vec3(0),vec3(dims.xyz));
            if (any(isnan(q))) { sdfIncomplete(); return -1; }
            // On negative crossings q can round back onto the same plane
            // for hundreds of steps (especially grazing witness rays).
            // Select the outgoing cell within the cook's 0.002-cell pad.
            // Measure the step from the original, unbiased position.
            vec3 lookup = q + sign(d) * .0005;
            uvec3 cell = min(uvec3(max(lookup,vec3(0))),dims.xyz-1u);
            uint index = cell.x + dims.x*(cell.y + dims.y*cell.z);
            uint slot = h.x + 3u + index/2u;
            if (slot >= size-1u) { sdfIncomplete(); return -1; }
            vec4 pair = scene[slot];
            vec2 info = (index&1u)==0u ? pair.xy : pair.zw;
            vec3 f = q - vec3(cell);
            // The ball around the sampled center is empty. If we are
            // inside, solve |off + d*t|^2 = radius^2 for the forward exit.
            // Keep the distance bias and round the step slightly inward.
            vec3 off = (f - .5) * width;
            float radius = max(0., abs(info.x) - .001 * width);
            float along = dot(d, off);
            float inside = radius*radius - dot(off, off);
            float safe = inside > 0. ?
                (sqrt(inside*norm2 + along*along) - along) * (.999995 / norm2) : 0.;
            if (safe > width) {
                t += safe;
                continue;
            }
            uint tagged = floatBitsToUint(info.y);
            uint begin = tagged & 0x7fffffffu;
            uint end = floatBitsToUint((index&1u)==0u ? pair.w : scene[slot+1u].y) & 0x7fffffffu;
            if (begin > end || end > 4u*(size-h.z)) { sdfIncomplete(); return -1; }
            vec3 boundary = step(vec3(0), d);
            if (tagged != begin) {
                // One packed pair of word offsets per child, relative to
                // this cell. Do not step through a sibling's candidates.
                if (end - begin < 64u) { sdfIncomplete(); return -1; }
                uvec3 child = min(uvec3(max((lookup - vec3(cell))*4., vec3(0))), uvec3(3));
                uint j = begin + child.x + 4u*child.y + 16u*child.z;
                uint range = floatBitsToUint(scene[h.z + j/4u][j%4u]);
                uint lo = range & 65535u, hi = range >> 16u;
                if (lo < 64u || lo > hi || hi > end-begin) { sdfIncomplete(); return -1; }
                end = begin + hi;
                begin += lo;
                boundary = (vec3(child) + boundary) * .25;
            }
            vec3 paths = mix((boundary-f)*inv, vec3(1e30), equal(d,vec3(0)));
            float exitT = t + max(0.,min(paths.x,min(paths.y,paths.z))) + width*.00025;
            for (uint j=begin; j<end; ++j) {
                uint id = floatBitsToUint(scene[h.z + j/4u][j%4u]);
                if (id >= dims.w || id >= (size-h.w)/3u) { sdfIncomplete(); return -1; }
                uint a = h.w + 3u*id;
#ifdef DDGI_METRICS
                sdfTests++;
#endif
                float distance = sdfTriangle(p, turn, shear, aligned.z,
                                             scene[a].xyz, scene[a+1u].xyz, scene[a+2u].xyz);
                if (distance >= epsilon && distance < best) {
                    // Let all three loops finish at their regular exits.
                    if (anyHit) {
                        end = j;
                        stop = t;
                        instance = footer.x;
                    }
                    best = distance;
                    found = int(h.y+id);
                    sdfNormal = axes;
                }
            }
            stop = min(stop,best);
            t = max(exitT, t + safe);
        }
    }
    return found;
}
