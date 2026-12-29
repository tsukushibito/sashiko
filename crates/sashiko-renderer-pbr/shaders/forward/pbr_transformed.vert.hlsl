#define SASHIKO_MORPH
#include "raster_vertex.hlsli"
#include "transforms.hlsli"
#include "meadow.hlsli"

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
#ifndef SASHIKO_CROWN_SURFACE
#ifndef SASHIKO_RECEIVER
    BISTRO_LOCATION(5) float2 lightmap_uv : TEXCOORD5;
#endif
    BISTRO_LOCATION(6) nointerpolation uint lightmap_slot : TEXCOORD6;
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(7) float2 uv1 : TEXCOORD7;
#endif
    float4 clip_position : SV_Position;
};

PbrVertex main(MeshVertex vertex, uint instance_id : SV_InstanceID) {
#if !defined(SASHIKO_CROWN_SURFACE) && !defined(RENDERER_MODEL_LIGHTMAP) && !defined(SASHIKO_RECEIVER) && !defined(SASHIKO_NO_TANGENT) && !defined(SASHIKO_NO_UV0)
    if(parameters.first_transform==0xffffffffu) {
        BladeVertex v=blade_vertex(transform_address(0u,instance_id),vertex.position,camera);
        PbrVertex o=(PbrVertex)0;
        o.clip_position=project_vertex(camera.view_projection,v.position);
        o.world_position=v.position;
        o.world_normal=v.normal;
        o.world_tangent=v.tangent;
        o.texcoord=v.uv;
        o.mirrored=v.mask<<1;
        return o;
    }
#endif
    uint address = transform_address(parameters.first_transform, instance_id);
    TransformRows model = load_transform_rows(address);
    TransformRows normal = load_transform_rows(address + 48u);
    float2 uv = vertex.uv;
    transform_mesh_uv(vertex.position, uv, normal.z.w);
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
#if defined(RENDERER_LIGHTMAP)
#ifndef SASHIKO_RECEIVER
    output.lightmap_uv = vertex.surface_uv.xy;
#endif
    output.lightmap_slot = parameters.slot + (uint)vertex.surface_uv.z;
#elif !defined(SASHIKO_CROWN_SURFACE)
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
