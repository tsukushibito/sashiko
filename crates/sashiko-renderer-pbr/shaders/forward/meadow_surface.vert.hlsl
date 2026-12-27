// The same grid, page and reconstruction as the masked camera prepass.
// Only the grid position is read. Blades have neither a model transform
// offset nor a baked lightmap slot.
#include "raster_vertex.hlsli"
#include "transforms.hlsli"
#include "meadow.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct Output {
    BISTRO_LOCATION(0) float3 position : TEXCOORD0;
    BISTRO_LOCATION(1) float3 normal : TEXCOORD1;
    BISTRO_LOCATION(2) float4 tangent : TEXCOORD2;
    BISTRO_LOCATION(3) float2 uv : TEXCOORD3;
    BISTRO_LOCATION(4) nointerpolation uint flags : TEXCOORD4;
    // Unbaked pbr_transformed crowns supply zero in the chart slots.
    // A grass instance supplies its projected bend and two motion bytes.
    BISTRO_LOCATION(5) float2 bend_uv : TEXCOORD5;
    BISTRO_LOCATION(6) nointerpolation uint bend_bits : TEXCOORD6;
    float4 pixel : SV_Position;
};

Output main(BISTRO_LOCATION(0) float3 grid : TEXCOORD0, uint index : SV_InstanceID) {
    uint address = transform_address(0u, index);
    BladeVertex v = blade_vertex(address, grid, camera);
    Output o;
    o.position = v.position;
    o.normal = v.normal;
    o.tangent = v.tangent;
    o.uv = v.uv;
    o.flags = v.mask << 1;
    // The unbaked wind stream can use the otherwise empty chart varying.
    // Project only the change of bend. Camera motion comes from depth.
    o.bend_uv = 0.;
    o.bend_bits = 0u;
    [branch] if (grid.z >= 0. && grid.z < 16.) {
        uint packed = uint(asfloat(transform_table.Load(address + 68u)));
        o.bend_bits = (packed >> 8u) & 0xffffu;
        float2 delta = float2(int(packed << 16u) >> 24, int(packed << 8u) >> 24) / 3072.;
        float3 radial = v.position - asfloat(transform_table.Load4(address)).xyz;
        float3 shift = float3(delta.x, 0., delta.y) * max(0., radial.y);
        // First derivative of bend_organ's inextensible arc at this point.
        shift -= radial * (dot(radial, shift) / max(1.e-8, dot(radial, radial)));
        float4 clip = project_scene(camera.view_projection, v.position);
        float4 old = clip + camera.view_projection[0] * shift.x
                         + camera.view_projection[1] * shift.y + camera.view_projection[2] * shift.z;
        o.bend_uv = (old.xy / max(old.w, 0.02) - clip.xy / max(clip.w, 0.02)) * 0.5;
    }
    o.pixel = project_vertex(camera.view_projection, v.position);
    return o;
}
