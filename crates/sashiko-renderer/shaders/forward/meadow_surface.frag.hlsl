// The camera prepass already includes the same masked grass. Early tests
// reject hidden fragments before sampling leaf detail. We still apply the
// mask and LOD coverage here for coplanar triangles with equal depth.
#include "lod.hlsli"
#include "material_sampling.hlsli"
#include "octahedral.hlsli"
#include "meadow_water.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);

struct Input {
    BISTRO_LOCATION(0) float3 position : TEXCOORD0;
    BISTRO_LOCATION(1) float3 normal : TEXCOORD1;
    BISTRO_LOCATION(2) float4 tangent : TEXCOORD2;
    BISTRO_LOCATION(3) float2 uv : TEXCOORD3;
    BISTRO_LOCATION(4) nointerpolation uint flags : TEXCOORD4;
    float4 pixel : SV_Position;
    bool front : SV_IsFrontFace;
};

struct Sample {
    uint2 xy : SV_Target0;
    uint2 z_plane : SV_Target1;
    float4 albedo : SV_Target2;
    uint2 detail : SV_Target3;
};

uint pack_pair(uint2 pair) {
    return pair.x | (pair.y << 16);
}

[earlydepthstencil]
Sample main(Input i) {
    // Derivatives belong to this triangle, even at a subpixel silhouette.
    float3 plane = unit_or(cross(ddx(i.position), ddy(i.position)), float3(0, 0, 0));
    Surface s = sample_material(i.normal, i.tangent, i.uv, i.front).surface;
    apply_lod_coverage(i.flags & 1023u, i.pixel.xy);
    meadow_surface(s, i.flags, i.uv);
    leaf_receiver(s, plane, camera.light_color.w > 0.0
        ? -camera.camera_forward_blend.xyz : camera.eye.xyz - i.position);

    // Keep the forward pass's FP32 position for shadow page addressing.
    // Reserve zero in the receiver word for the cleared background.
    float2 receiver = saturate(oct_encode(s.geometric_normal) * 0.5 + 0.5);
    float2 normal = saturate(oct_encode(s.normal) * 0.5 + 0.5);
    // Keep the two normal words and FP32 shadow address intact. The
    // source AO is 8-bit. Reuse its high byte for sky loss and organ.
    uint response = uint(round(saturate(s.occlusion) * 255.))
                  | (uint(round(s.overhead * 63.)) << 8u)
                  | (s.grass_kind << 14u)
                  | (uint(round(saturate(s.transmission) * 65535.)) << 16u);
    Sample o;
    o.xy = asuint(i.position.xy);
    o.z_plane = uint2(asuint(i.position.z), pack_pair(1u + uint2(round(receiver * 65534.0))));
    o.albedo = float4(min(s.base_color, 65504.0), s.roughness);
    o.detail = uint2(pack_pair(uint2(round(normal * 65535.0))), response);
    return o;
}
