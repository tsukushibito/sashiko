// One independent, axis-aligned box per invocation. All quantities are
// signed integers in 1/65536 metre units per tick. See independent.rs.
struct Input {
    int4 position_gravity;
    int4 velocity_bounce;
    int4 lower_drag;
    int4 upper;
};
struct Output {
    int4 position_faces;
    int4 velocity;
};
StructuredBuffer<Input> boxes : register(t0, space0);
#ifdef __spirv__
[[vk::ext_decorate(25)]] // NonReadable
#endif
RWStructuredBuffer<Output> result : register(u1, space0);

static const int EDGE = 536870912;
static const int SPEED = 4194304;

[numthreads(64, 1, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    Input box = boxes[tid.x];
    // Bound every intermediate even for arbitrary buffer bits. No signed
    // addition, product or negation below can exceed 2^30 in magnitude.
    int3 p = clamp(box.position_gravity.xyz, -EDGE, EDGE);
    int3 v = clamp(box.velocity_bounce.xyz, -SPEED, SPEED);
    int bounce = clamp(box.velocity_bounce.w, 0, 256);
    int drag = clamp(box.lower_drag.w, 0, 256);
    v.y = clamp(v.y + clamp(box.position_gravity.w, -SPEED, SPEED), -SPEED, SPEED);
    int faces = 0;
    [unroll] for (int axis = 0; axis < 3; ++axis) {
        int q = p[axis] + v[axis];
        int lo = box.lower_drag[axis];
        int hi = box.upper[axis];
        p[axis] = min(max(q, lo), hi);
        bool lower = q <= lo && v[axis] < 0;
        bool upper = q >= hi && v[axis] > 0;
        if (lower || upper) {
            faces |= int(1u << (axis * 2 + int(upper)));
            v[axis] = -(v[axis] * bounce) / 256;
        }
    }
    if ((faces & 4) != 0) {
        v.xz = (v.xz * (256 - drag)) / 256;
    }
    Output output;
    output.position_faces = int4(p, faces);
    output.velocity = int4(v, 0);
    result[tid.x] = output;
}
