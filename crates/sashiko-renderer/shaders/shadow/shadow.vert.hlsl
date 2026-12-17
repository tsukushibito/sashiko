#include "raster_vertex.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

#if !defined(RENDERER_CAMERA_DEPTH) || defined(SASHIKO_VISIBILITY)
struct ShadowParameters {
#ifdef SASHIKO_VISIBILITY
    uint draw_id;
#else
    uint cascade_index;
#endif
};

#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<ShadowParameters> parameters : register(b7, space0);
#endif

struct ShadowVertex {
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(0) float2 texcoord : TEXCOORD0;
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
    BISTRO_LOCATION(0) float3 position : TEXCOORD0
#ifndef SASHIKO_NO_UV0
    , BISTRO_LOCATION(3) float2 uv : TEXCOORD3
#endif
#ifdef SASHIKO_UV1
    , BISTRO_LOCATION(5) float2 uv1 : TEXCOORD5
#endif
) {
    ShadowVertex output;
#ifdef RENDERER_CAMERA_DEPTH
    output.clip_position = project_vertex(camera.view_projection, position);
#else
    uint cascade = min(parameters.cascade_index, 3u);
    output.clip_position = project_vertex(camera.shadow_view_projection[cascade], position);
#endif
#ifndef SASHIKO_NO_UV0
    output.texcoord = uv;
#endif
#ifdef SASHIKO_UV1
    output.uv1 = uv1;
#endif
#ifdef SASHIKO_VISIBILITY
    output.draw_id = parameters.draw_id;
#endif
    return output;
}
