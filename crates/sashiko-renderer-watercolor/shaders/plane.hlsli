// See reflection.rs. All offsets are float4 aligned.
struct Plane {
    float4 center;     // xyz, guard-band clip scale
    float4 shape;      // xz radii, bank width, elliptical
    float4 filter;     // facing, grazing, horizontal blur, highlight spread
    float4 motion;     // x/y gains, wave count, ring count
    float4 tint;       // reflected RGB multiplier, local diffuse response
    float4 waves[8];   // xz angular frequency, phase, height
    float4 rings[96];  // xz, radius, inverse width; gain, reserved
};
ConstantBuffer<Plane> plane : register(b5);
