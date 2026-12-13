// A workgroup evaluates at most one probe. Four sets of 32 directions
// fit in a group; no assumption about hardware subgroup width is needed.
shared uint requested, writer, incomplete;
#ifdef PLACEMENT_METRICS
shared uint totalQueries;
#endif
shared vec3 offsets[5];
shared uint quality[5]; // bits 0,1: valid and clear
shared uvec2 ranges[8];
shared uint surface[384], seen[384];
shared float areaOf[384];
shared uint target[2], choose;
// Eight adjacent cells share the 3x3x3 neighborhood. Cache active
// positions in logical order, including across physical ring wraps.
shared vec4 neighbor[27];

void cacheNeighbor(uint index, uint level, ivec3 logical, uint slots) {
    ivec3 q = logical + ivec3(index % 3u, index / 3u % 3u, index / 9u) - ivec3(1);
    neighbor[index] = vec4(0.);
    if (!inGrid(q) || frame.x == 0u) return;
    uint other = physicalSlot(uvec3(q), level);
    if (other >= slots) return;
    vec4 meta = atlas[other * probeStride + metadata];
    if (meta.w > 0.) neighbor[index] = vec4(gridPosition(other) + meta.xyz, 1.);
}

vec4 observe(vec3 offset, uint i) {
    vec3 d = placementDirection(i);
    bool back;
    float t = tracePlacement(anchor + offset, d, traceLimit, back);
    return vec4(d, back ? -t : t);
}

vec3 assess(uint k, uint start, float inset) {
    Clearance test = inspect(anchor + offsets[k], inset, start);
    quality[k] = uint(test.valid) | (uint(test.clear) << 1u);
    return test.escape;
}

bool duplicate(uint k) {
    for (uint j = 0u; j < k; ++j)
        if (offsets[k] == offsets[j]) return true;
    return false;
}

// Keep the loops over samples, neighbors and candidates rolled: each
// contains a full traversal, especially expensive for the SDF path.
// Each lane tests up to three surface samples. A zero address means no
// sample or an adjacent probe already covers it. Reuse the old point's test
// in the area sum. Valid sample rows start past the placement headers.
void findRequired(uint index) {
    uint c = index / 48u, i = index % 48u;
    surface[index] = 0u;
    seen[index] = 0u;
    if (i >= ranges[c].y) return;
    uint w = ranges[c].x + 2u * i;
    vec3 pt = uintBitsToFloat(rows[w].xyz);
    vec3 normal = uintBitsToFloat(rows[w + 1u].xyz);
    if (frame.x != 0u) {
        [[dont_unroll]] for (uint j = 0u; j < 8u; ++j) {
            if (j == c) continue;
            ivec3 q = ivec3(1) + corner(j) - corner(c);
            vec4 meta = neighbor[q.x + 3 * q.y + 9 * q.z];
            if (meta.w > 0. && covers(meta.xyz, pt, normal))
                return;
        }
    }
    areaOf[index] = uintBitsToFloat(rows[w].w);
    surface[index] = w;
    if ((quality[0] & 1u) != 0u && covers(anchor + offsets[0], pt, normal))
        seen[index] = 1u;
}

// Keep the first two largest uncovered areas in the original scan order.
// Only the final two need a clearance query.
void findTargets() {
    choose = uint(quality[0] != 3u);
    target[0] = target[1] = 0u;
    float best = 0., second = 0.;
    for (uint c = 0u; c < 8u; ++c) {
        for (uint i = 0u; i < ranges[c].y; ++i) {
            uint index = 48u * c + i, w = surface[index];
            if (w == 0u || seen[index] != 0u) continue;
            choose = 1u;
            float area = areaOf[index];
            if (area > best) {
                target[1] = target[0];
                second = best;
                target[0] = w;
                best = area;
            } else if (area > second) {
                target[1] = w;
                second = area;
            }
        }
    }
}

void score(uint index) {
    uint w = surface[index];
    if (w == 0u) return;
    vec3 pt = uintBitsToFloat(rows[w].xyz);
    vec3 normal = uintBitsToFloat(rows[w + 1u].xyz);
    uint mask = seen[index];
    [[dont_unroll]] for (uint k = 1u; k < 5u; ++k) {
        if ((quality[k] & 1u) != 0u && covers(anchor + offsets[k], pt, normal))
            mask |= 1u << k;
    }
    seen[index] = mask;
}

void commitBest(uint at) {
    float best = -1.;
    bool bestClear = false;
    vec3 chosen = offsets[0];
    for (uint k = 0u; k < 5u; ++k) {
        if ((quality[k] & 1u) == 0u) continue;
        float sum = 0.;
        for (uint c = 0u; c < 8u; ++c) {
            for (uint i = 0u; i < ranges[c].y; ++i) {
                uint index = 48u * c + i;
                if ((seen[index] & (1u << k)) != 0u)
                    sum += areaOf[index];
            }
        }
        bool clear = (quality[k] & 2u) != 0u;
        bool better = best < 0. || (clear && !bestClear);
        if (clear == bestClear)
            better = sum > best || (sum == best && chosen != offsets[0] &&
                     length(offsets[k] / spacing) < length(chosen / spacing));
        if (better) {
            best = sum;
            bestClear = clear;
            chosen = offsets[k];
        }
    }
    if (chosen != offsets[0]) rows[at] = uvec4(floatBitsToUint(chosen), 1u);
}

void place(uint probe, uint level, uint slots, ivec3 logical, ivec3 absolute, vec3 old, float inset) {
    uint at = proposal(probe), lane = gl_LocalInvocationIndex;
    if (lane == 0u) {
        incomplete = 0u;
#ifdef PLACEMENT_METRICS
        totalQueries = 0u;
#endif
        offsets[0] = old;
        offsets[1] = vec3(0);
    }
    // All three tasks read immutable inputs until the next barrier.
    if (lane < 32u) {
        observations[lane] = observe(old, lane);
    } else if (lane < 40u) {
        uint cell = lane - 32u;
        ivec3 base = logical - corner(cell);
        ranges[cell] = inGrid(base) && inGrid(base + ivec3(1))
            ? witnesses(level, absolute - corner(cell), slots) : uvec2(0);
    } else if (lane >= 64u && lane < 91u) {
        cacheNeighbor(lane - 64u, level, logical, slots);
    }
    barrier();
    if (lane == 0u) {
        vec3 escape = old + assess(0u, 0u, inset);
        offsets[2] = length(escape / spacing) >= 0.45 ? old : escape;
    }
    barrier();
    [[dont_unroll]] for (uint i = lane; i < 384u; i += 128u)
        findRequired(i);
    barrier();
    if (lane == 0u) findTargets();
    barrier();
    if (DDGI_UNIFORM(choose) != 0u) {
        if (lane < 2u) {
            uint w = target[lane];
            vec3 offset = old;
            if (w != 0u) {
                vec3 pt = uintBitsToFloat(rows[w].xyz);
                vec3 n = uintBitsToFloat(rows[w + 1u].xyz);
                bool back;
                float gap = tracePlacement(pt, n, 2. * inset, back) * .5;
                offset = boundOffset(pt + n * gap - anchor);
            }
            offsets[3u + lane] = offset;
        }
        barrier();
        uint k = 1u + lane / 32u;
        bool test = !duplicate(k);
        if (test) observations[lane] = observe(offsets[k], lane % 32u);
        barrier();
        if (lane % 32u == 0u) {
            if (test) assess(k, lane, inset);
            else quality[k] = 0u;
        }
        barrier();
        [[dont_unroll]] for (uint i = lane; i < 384u; i += 128u) score(i);
    }
#ifdef SDF
    if (sdfUnknown) atomicOr(incomplete, 1u);
#endif
#ifdef PLACEMENT_METRICS
    atomicAdd(totalQueries, queries);
#endif
    barrier();
    // The lane that scheduled this probe also completes its SSBO row.
    // The barriers above exchange only workgroup memory.
    if (lane == writer) {
        if (incomplete != 0u) {
            rows[at].w = 0u;
            rows[at + 1u].x = 1u;
        } else if (choose != 0u) {
            commitBest(at);
        }
#ifdef PLACEMENT_METRICS
        uint counter = uint(rows.length()) - 2u * (slots - probe);
        rows[at + 1u].w = totalQueries;
        rows[counter + 1u].zw = uvec2(totalQueries, incomplete);
#endif
    }
}
