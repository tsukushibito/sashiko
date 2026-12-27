// Light only the closest surviving leaf. The scene supplies a single fill
// colour and the usual PBR light, probe, reflection and shadow bindings.
#define SASHIKO_LEAF_CARDS
#include "octahedral.hlsli"
#include "pbr_lighting.hlsli"

ConstantBuffer<MaterialData> material : register(b1, space0);
Texture2D<uint2> xy : register(t0, space1);
Texture2D<uint2> z_plane : register(t1, space1);
Texture2D<float4> albedo : register(t2, space1);
Texture2D<uint2> detail : register(t3, space1);

float2 unpack_pair(uint pair) {
    return float2(pair & 65535u, pair >> 16);
}

ShadedPixel main(float4 pixel : SV_Position) {
    int3 addr = int3(pixel.xy, 0);
    uint2 receiver = z_plane.Load(addr);
    if (receiver.y == 0u) discard;
    float3 world = asfloat(uint3(xy.Load(addr), receiver.x));
    float4 base = albedo.Load(addr);
    uint2 leaf = detail.Load(addr);

    Surface s = (Surface)0;
    s.base_color = base.rgb;
    s.normal = oct_decode(unpack_pair(leaf.x) * (2.0 / 65535.0) - 1.0);
    s.geometric_normal = oct_decode((unpack_pair(receiver.y) - 1.0) * (2.0 / 65534.0) - 1.0);
    s.diffuse_roughness = s.roughness = base.w;
    s.occlusion = float(leaf.y & 255u) / 255.;
    s.overhead = float((leaf.y >> 8u) & 63u) / 63.;
    s.grass_kind = (leaf.y >> 14u) & 3u;
    s.transmission = float(leaf.y >> 16u) / 65535.;
    if (base.w < 0.) {
        s.transmission = float((leaf.y >> 16u) & 255u) / 255.;
        s.diffuse_roughness = s.roughness = float(leaf.y >> 24u) / 255.;
    }
    float cavity = s.occlusion;
    if (s.grass_kind == 3u) {
        s.grass_kind = 0u;
        s.woodland = 1u + (leaf.y >> 31u);
        s.transmission = float((leaf.y >> 16u) & 255u) / 255.;
        cavity = float((leaf.y >> 24u) & 127u) / 127.;
    }
    s.emissive = material.emissive_normal_scale.rgb * s.base_color * cavity;
    s.leaf_cluster = true;
    // Same defaults as apply_lightmap with slot zero.
    s.sky_visibility = 1.0;
    if (baked_debug() > 0u) {
        s.occlusion = 1.0;
        s.emissive = 0.0;
    }
    BrdfInputs brdf = make_brdf_inputs(world, s);
    float3 color = evaluate_lighting(world, s, brdf, s.geometric_normal);
    float3 hdr = clamp(color * scene_gain(camera.light_color.w), 0.0, 65504.0);
    return shaded_pixel(float4(hdr, 1.0), s);
}
