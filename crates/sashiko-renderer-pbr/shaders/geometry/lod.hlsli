// Bit 0 carries mirror parity, the rest controls complementary coverage.
// Apply after material sampling so implicit derivatives remain available.
void apply_lod_coverage(uint flags, float2 position) {
    uint transition = flags >> 1;
    if (transition != 0u) {
        float rank = frac(52.982*frac(dot(floor(position),float2(.06711,.00584))));
        bool fine = rank < float(transition & 255u)/255.;
        if (fine == ((transition & 256u) != 0u)) discard;
    }
}
