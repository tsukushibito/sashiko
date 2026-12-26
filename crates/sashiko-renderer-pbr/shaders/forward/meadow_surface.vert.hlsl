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
    float4 pixel : SV_Position;
};

Output main(BISTRO_LOCATION(0) float3 grid : TEXCOORD0, uint index : SV_InstanceID) {
    BladeVertex v = blade_vertex(transform_address(0u, index), grid, camera);
    Output o;
    o.position = v.position;
    o.normal = v.normal;
    o.tangent = v.tangent;
    o.uv = v.uv;
    o.flags = v.mask << 1;
    o.pixel = project_vertex(camera.view_projection, v.position);
    return o;
}
