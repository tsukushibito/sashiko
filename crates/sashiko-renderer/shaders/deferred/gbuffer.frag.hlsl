#include "lod.hlsli"
#include "material_sampling.hlsli"
#include "octahedral.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);
Texture2D<float4> irradiance_image : register(t0, space2);
#include "probe_volume.hlsli"
#include "lightmap.hlsli"
struct PixelInput {
    BISTRO_LOCATION(0) float3 world_position : TEXCOORD0;
    BISTRO_LOCATION(1) float3 world_normal : TEXCOORD1;
    BISTRO_LOCATION(2) float4 world_tangent : TEXCOORD2;
    BISTRO_LOCATION(3) float2 texcoord : TEXCOORD3;
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    BISTRO_LOCATION(4) nointerpolation uint mirrored : TEXCOORD4;
#endif
    BISTRO_LOCATION(5) float2 lightmap_uv : TEXCOORD5;
    BISTRO_LOCATION(6) nointerpolation uint lightmap_slot : TEXCOORD6;
#if defined(INDIRECT_SHADOW) || defined(BISTRO_TRANSFORMED_DIRECTIONS)
    float4 pixel : SV_Position;
#endif
    bool front_facing : SV_IsFrontFace;
};

struct GBuffer {
    float4 base_metallic : SV_Target0;
    float4 normal_roughness : SV_Target1;
    float4 emissive_occlusion : SV_Target2;
    float4 diffuse_parameters : SV_Target3;
};

GBuffer main(PixelInput input) {
#ifdef SHADOW_HALF_RESOLVE
    float2 depth_slope = float2(ddx(input.pixel.z), ddy(input.pixel.z));
#endif
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    input.front_facing = input.front_facing != ((input.mirrored & 1u) != 0u);
#endif
    // Evaluate derivatives before the alpha/LOD discards.
    float3 plane = unit_or(cross(ddx(input.world_position), ddy(input.world_position)), float3(0,0,0));
    UvGradient lightmap = material_uv_gradient(input.lightmap_uv);
    float4 lightmap_grad = float4(lightmap.dx, lightmap.dy);
    Surface surface = sample_material(
        input.world_normal, input.world_tangent, input.texcoord, input.front_facing).surface;
    leaf_receiver(surface, plane, camera.light_color.w > 0.0
        ? -camera.camera_forward_blend.xyz : camera.eye.xyz - input.world_position);
    apply_lightmap(surface,input.lightmap_slot,input.front_facing,input.lightmap_uv, lightmap_grad, input.world_position
#ifdef INDIRECT_SHADOW
        , input.pixel.xyz
#ifdef SHADOW_HALF_RESOLVE
        , depth_slope
#endif
#endif
    );
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    apply_lod_coverage(input.mirrored, input.pixel.xy);
#endif
    GBuffer result;
    result.base_metallic = float4(surface.base_color, surface.metallic);
    result.normal_roughness = float4(
        oct_encode(surface.normal), surface.roughness, pack_geometric_normal(surface.geometric_normal));
    result.emissive_occlusion = float4(min(surface.emissive * scene_gain(camera.light_color.w), 65504.0), surface.occlusion);
    uint r = uint(round(saturate(surface.diffuse_roughness)*65535.0));
    uint reflection = (surface.lightmapped_reflection ? 128u : 0u) + uint(round((1.0 - surface.sky_visibility) * 127.0));
    // Preserve the diffuse model in bits 0..1. Leaf flag and transmission
    // occupy the remaining bits of this existing UNORM8 channel.
    uint policy = surface.diffuse_model | (surface.leaf_cluster
        ? (4u | (uint(round(surface.transmission * 31.0)) << 3u)) : 0u);
    result.diffuse_parameters = float4(policy, r & 255u, r >> 8u, reflection) / 255.0;
    return result;
}
