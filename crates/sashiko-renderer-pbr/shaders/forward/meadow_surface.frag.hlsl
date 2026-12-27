// The camera prepass already includes the same masked foliage. Early tests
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
    // Match the full transformed vertex signature, including the DXIL
    // register assigned to SV_Position. Only unbaked crowns use this pass.
    BISTRO_LOCATION(5) float2 lightmap_uv : TEXCOORD5;
    BISTRO_LOCATION(6) nointerpolation uint lightmap_slot : TEXCOORD6;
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
    bool front = i.front != ((i.flags & 1u) != 0u);
    Surface s = sample_material(i.normal, i.tangent, i.uv, front).surface;
    float cavity = s.occlusion;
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
    uint kind = s.grass_kind;
    uint high = uint(round(saturate(s.transmission) * 65535.));
    if (s.woodland != 0u) {
        // Tree atlases have 8-bit transmission. Store the original cavity
        // for the fill term separately from the neighbouring crowns' AO.
        kind = 3u;
        high = uint(round(saturate(s.transmission) * 255.))
             | (uint(round(saturate(cavity) * 127.)) << 8u)
             | ((s.woodland - 1u) << 15u);
    }
    // Only moving grass reuses albedo.w. In that case keep roughness
    // beside transmission at the source maps' precision, leaving the
    // original FP32 receiver position and both normals untouched.
    float tail = s.roughness;
    if (s.woodland == 0u && any(i.lightmap_uv != 0.)) {
        float2 shift = i.lightmap_uv;
        int2 q = int2(round(sign(shift) * min(63., sqrt(abs(shift)) * 512.)));
        if (any(q != 0)) {
            uint2 code = uint2(q + 63);
            // The sum is an ordinary, finite half. Negative values are
            // disjoint from both cleared pixels and material roughness.
            tail = -f16tof32(0x1000u + code.x + (code.y << 7u));
            high = uint(round(saturate(s.transmission) * 255.))
                 | (uint(round(saturate(s.roughness) * 255.)) << 8u);
        }
    }
    uint response = uint(round(saturate(s.occlusion) * 255.))
                  | (uint(round(s.overhead * 63.)) << 8u)
                  | (kind << 14u)
                  | (high << 16u);
    Sample o;
    o.xy = asuint(i.position.xy);
    o.z_plane = uint2(asuint(i.position.z), pack_pair(1u + uint2(round(receiver * 65534.0))));
    o.albedo = float4(min(s.base_color, 65504.0), tail);
    o.detail = uint2(pack_pair(uint2(round(normal * 65535.0))), response);
    return o;
}
