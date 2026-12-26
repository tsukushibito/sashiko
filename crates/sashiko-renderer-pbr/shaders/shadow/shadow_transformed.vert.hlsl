#include "raster_vertex.hlsli"
#include "transforms.hlsli"
#include "meadow.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct Parameters {
#ifndef RENDERER_CAMERA_DEPTH
    uint cascade_index;
#endif
    uint first_transform;
#ifdef SASHIKO_VISIBILITY
    uint draw_id;
#endif
};

#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Parameters> parameters : register(b7, space0);

struct ShadowVertex {
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(0) float2 texcoord : TEXCOORD0;
#endif
#ifndef SASHIKO_NO_PARITY
    BISTRO_LOCATION(1) nointerpolation uint mirrored : TEXCOORD1;
#endif
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(2) float2 uv1 : TEXCOORD2;
#endif
#ifdef SASHIKO_VISIBILITY
    BISTRO_LOCATION(3) nointerpolation uint draw_id : TEXCOORD3;
#endif
    float4 clip_position : SV_Position;
};

ShadowVertex main(
    BISTRO_LOCATION(0) float3 position : TEXCOORD0,
    BISTRO_LOCATION(3) float2 uv : TEXCOORD3,
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(5) float2 uv1 : TEXCOORD5,
#endif
    uint instance_id : SV_InstanceID
) {
#ifndef RENDERER_CAMERA_DEPTH
    uint cascade = min(parameters.cascade_index, 3u);
#endif
#if defined(RENDERER_CAMERA_DEPTH) && !defined(SASHIKO_VISIBILITY) && !defined(SASHIKO_NO_UV0) && !defined(SASHIKO_NO_PARITY)
    if(parameters.first_transform==0xffffffffu) {
        BladeVertex v=blade_vertex(transform_address(0u,instance_id),position,camera);
        ShadowVertex o=(ShadowVertex)0;
        o.clip_position=project_vertex(camera.view_projection,v.position);
        o.texcoord=v.uv;
        o.mirrored=v.mask<<1;
        return o;
    }
#endif
    uint address = transform_address(parameters.first_transform, instance_id);
    float morph = asfloat(transform_table.Load(address + 92u));
    transform_mesh_uv(position, uv, morph);
    float3 world = transform_position(load_transform_rows(address), position);
    ShadowVertex output;
#ifdef RENDERER_CAMERA_DEPTH
    output.clip_position = project_vertex(camera.view_projection, world);
#else
    output.clip_position = project_vertex(camera.shadow_view_projection[cascade], world);
#endif
#ifndef SASHIKO_NO_UV0
    output.texcoord = uv;
#endif
#ifdef SASHIKO_UV1
    output.uv1 = uv1;
#endif
#ifndef SASHIKO_NO_PARITY
    // Parity occupies the fourth float of the first normal row.
    output.mirrored = transform_is_mirrored(asfloat(transform_table.Load(address + 60u)));
#ifdef RENDERER_CAMERA_DEPTH
    // normal.y.w is the same complementary LOD mask as the Forward pass.
    output.mirrored |= uint(asfloat(transform_table.Load(address + 76u))) << 1;
#endif
#endif
#ifdef SASHIKO_VISIBILITY
    // The low ten bits identify a record in the selected transform page.
    output.draw_id = parameters.draw_id | (address / 96u);
#endif
    return output;
}
