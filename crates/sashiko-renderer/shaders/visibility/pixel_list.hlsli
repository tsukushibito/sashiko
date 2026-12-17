#include "dispatch_sizes.hlsli"
// The two indices are inverse mappings between screen and list order.
// The color planes live in list order, so a shading invocation owns a
// unique slot even if an arbitrary input list repeats pixel coordinates.
struct VisiblePixel {
    uint position;
    uint one_based_slot;
    uint2 planes[VIS_PLANES];
};
static const uint PIXEL_BYTES = 8u * (1u + VIS_PLANES);
uint2 pack_color(float4 c) {
    // Truncate finite values like the native HDR attachment. Express the
    // conversion in bits: PackHalf2x16 can round up on SPIR-V, and a
    // conversion immediately followed by its inverse can be folded.
    uint4 magnitude = min(asuint(abs(c)), 0x477fe000u); // 65504
    uint4 normal = (magnitude - 0x38000000u) >> 13u;   // exponent bias 127 -> 15
    uint4 subnormal = uint4(asfloat(min(magnitude, 0x38800000u)) * 16777216.0);
    uint4 h = select(magnitude < 0x38800000u, subnormal, normal)
        | ((asuint(c) >> 16u) & 0x8000u);
    return h.xy | (h.zw << 16u);
}
float4 unpack_color(uint2 c) {
    return f16tof32(uint4(c & 65535u, c >> 16u));
}
