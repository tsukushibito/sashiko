#define SASHIKO_MORPH
#include "raster_vertex.hlsli"
#include "transforms.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct Parameters {
    uint first_transform;
#ifdef RENDERER_MODEL_LIGHTMAP
    uint slot;
#endif
};

#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Parameters> parameters : register(b7, space0);

struct PbrVertex {
    BISTRO_LOCATION(0) float3 world_position : TEXCOORD0;
    BISTRO_LOCATION(1) float3 world_normal : TEXCOORD1;
#ifndef SASHIKO_NO_TANGENT
    BISTRO_LOCATION(2) float4 world_tangent : TEXCOORD2;
#endif
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(3) float2 texcoord : TEXCOORD3;
#endif
    BISTRO_LOCATION(4) nointerpolation uint mirrored : TEXCOORD4;
#ifndef SASHIKO_RECEIVER
    BISTRO_LOCATION(5) float2 lightmap_uv : TEXCOORD5;
#endif
    BISTRO_LOCATION(6) nointerpolation uint lightmap_slot : TEXCOORD6;
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(7) float2 uv1 : TEXCOORD7;
#endif
    float4 clip_position : SV_Position;
};

PbrVertex main(MeshVertex vertex, uint instance_id : SV_InstanceID) {
    uint address = transform_address(parameters.first_transform, instance_id);
    TransformRows model = load_transform_rows(address);
    TransformRows normal = load_transform_rows(address + 48u);
    // A terrain vertex carries its parent height and planar UV scale.
    float2 uv = vertex.uv;
    if (normal.z.w >= 1.) {
        vertex.position.y = lerp(vertex.position.y,uv.x,normal.z.w-1.);
        uv = vertex.position.xz*uv.y;
    } else if (normal.z.w < 0.) {
        uv = atlas_uv(uv, uint(min(-normal.z.w, 4351.)));
    }
    float3 world = transform_position(model, vertex.position);

    PbrVertex output;
    output.clip_position = project_vertex(camera.view_projection, world);
    output.world_position = world;
    output.world_normal = transform_direction(normal, vertex.normal);
    output.mirrored = transform_is_mirrored(normal.x.w);
#ifndef SASHIKO_NO_TANGENT
    // A reflected basis flips the tangent frame even when the physical
    // front-face classification is restored in the fragment shader.
    float handedness = output.mirrored != 0u ? -vertex.tangent.w : vertex.tangent.w;
    output.world_tangent = float4(transform_direction(model, vertex.tangent.xyz), handedness);
#endif
#ifndef SASHIKO_NO_UV0
    output.texcoord = uv;
#endif
#ifdef SASHIKO_UV1
    output.uv1 = vertex.uv1;
#endif
    // Bit 0 is still mirror parity. The two LODs share one threshold.
    output.mirrored |= uint(normal.y.w) << 1;
#ifdef RENDERER_LIGHTMAP
#ifndef SASHIKO_RECEIVER
    output.lightmap_uv = vertex.surface_uv.xy;
#endif
    output.lightmap_slot = parameters.slot + (uint)vertex.surface_uv.z;
#else
    output.lightmap_uv = 0.0;
#ifdef SASHIKO_QUALITY
    // The sign is still mirror parity. Untagged transforms have magnitude one.
    output.lightmap_slot = uint(abs(normal.x.w)) - 1u;
#else
    output.lightmap_slot = 0u;
#endif
#endif
    return output;
}
