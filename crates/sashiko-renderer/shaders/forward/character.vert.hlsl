#include "raster_vertex.hlsli"
#include "transforms.hlsli"
#include "direction_scale.hlsli"
#include "character_vertex.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct CharacterParameters {
    uint first_transform;
    uint effects;
    float pupil;
    uint reserved;
    float4 eye_rotation;
};

#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<CharacterParameters> parameters : register(b7, space0);

float3 surface_direction(TransformRows rows, float3 value) {
    uint magnitude = max(max_direction_magnitude(rows.x.xyz),
        max(max_direction_magnitude(rows.y.xyz), max_direction_magnitude(rows.z.xyz)));
    int shift = extreme_direction_shift(magnitude);
    if (shift != 0) {
        rows.x.xyz = shift_direction(rows.x.xyz, shift);
        rows.y.xyz = shift_direction(rows.y.xyz, shift);
        rows.z.xyz = shift_direction(rows.z.xyz, shift);
    }
    return transform_linear(rows, value);
}

CharacterVertex main(MeshVertex vertex, uint instance_id : SV_InstanceID) {
    uint address = transform_address(parameters.first_transform, instance_id);
    TransformRows model = load_transform_rows(address);
    TransformRows normal = load_transform_rows(address + 48u);
    uint parity = transform_is_mirrored(normal.x.w);

    CharacterVertex output;
    output.world = transform_position(model, vertex.position);
    output.pixel = project_vertex(camera.view_projection, output.world);
    output.normal = surface_direction(normal, vertex.normal);
    output.tangent = float4(surface_direction(model, vertex.tangent.xyz),
        parity == 0u ? vertex.tangent.w : -vertex.tangent.w);
    output.uv = vertex.uv;
    output.local = vertex.position;
    output.eye_rotation = parameters.eye_rotation;
    output.scale_pupil = float2(max(length(model.x.xyz), 1e-6), parameters.pupil);
    output.controls = (parameters.effects & 31u) | (parity << 5u) | (uint(normal.y.w) << 6u);
    output.axis = surface_direction(model, float3(0,0,1));
    return output;
}
