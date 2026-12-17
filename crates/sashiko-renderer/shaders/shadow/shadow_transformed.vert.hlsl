#include "raster_vertex.hlsli"
#include "transforms.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct Parameters {
#ifndef RENDERER_CAMERA_DEPTH
    uint cascade_index;
#endif
    uint first_transform;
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
    uint address = transform_address(parameters.first_transform, instance_id);
    float morph = asfloat(transform_table.Load(address + 92u));
    if (morph >= 1.) {
        position.y = lerp(position.y,uv.x,morph-1.);
        uv = position.xz*uv.y;
    } else if (morph < 0.) {
        uv = atlas_uv(uv, uint(min(-morph, 4351.)));
    }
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
    return output;
}
