// Keep these sixteen float4s in sync with frame::ViewData.
struct View {
    float4 c0, c1, c2, c3;
    float4 lightX, lightY, lightZ;
    float4 sun;       // to light, shadow strength
    float4 light;     // light color, hue shift
    float4 shade;     // shade color, dilution
    float4 paper;     // reflectance, turbulence
    float4 eye;       // position, tremor
    float4 range;     // near, far, orthographic, depth tolerance
    float4 pixel;     // inverse extent, diagnostic, paper scale
    float4 effects;   // bleed, edges, distortion, granulation
    float4 textureInfo; // relief, inverse filter extent, inverse shadow side
};
ConstantBuffer<View> view : register(b0);

float eyeDepth(float z) {
    float n = view.range.x;
    float f = view.range.y;
    return view.range.z > 0.5 ? lerp(n, f, z) : n / max(1e-20, lerp(1.0, n / max(f, 1e-20), z));
}
