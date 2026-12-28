// The first sixteen float4s match frame::ViewData in both wash variants.
struct View {
    float4 c0, c1, c2, c3;
    float4 lightX, lightY, lightZ;
    float4 sun;       // to light, shadow strength
    float4 light;     // light color, hue shift
    float4 shade;     // shade color, dilution
    float4 paper;     // reflectance, turbulence
    float4 eye;       // eye position or parallel direction to eye, tremor
    float4 range;     // near, far, orthographic, depth tolerance
    float4 pixel;     // inverse extent, diagnostic, paper scale
    float4 effects;   // bleed, edges, distortion, granulation
    float4 textureInfo; // relief, inverse filter extent, inverse shadow side
#ifdef WATERCOLOR_POINTS
    // Two float4s per source. Only the extended wash reads this suffix.
    float4 points[2 * WATERCOLOR_POINTS];
#endif
};
ConstantBuffer<View> view : register(b0);

float3 toEye(float3 world) {
    return view.range.z > 0.5 ? view.eye.xyz : view.eye.xyz - world;
}

float eyeDepth(float z) {
    float n = view.range.x;
    float f = view.range.y;
    return view.range.z > 0.5 ? lerp(n, f, z) : n / max(1e-20, lerp(1.0, n / max(f, 1e-20), z));
}

// Address 2x2 blocks in full pixel coordinates, including a partial last
// block. The selected lane (0..3) is exactly representable in binary16.
float2 clampBlock(float2 block) {
    return clamp(block, 0.0, round(1.0 / view.textureInfo.yz) - 1.0);
}

float2 laneUV(float2 block, uint lane) {
    return (2.0 * block + float2(lane & 1u, lane >> 1u) + 0.5) * view.pixel.xy;
}

// The 2-bit lane and a 9-bit local wetness fit exactly in one half's
// integer range (0..2047). Never quantize the depth used for occlusion.
float blockInfo(uint lane, float wet) {
    return float(lane + 4u * uint(round(511.0 * saturate(wet))));
}

uint blockLane(float info) {
    return uint(info) & 3u;
}

float blockWet(float info) {
    return saturate(float(uint(info) >> 2u) * (view.effects.x / 511.0));
}

float luminance(float3 pigment) {
    return dot(pigment, float3(0.25, 0.62, 0.13));
}
