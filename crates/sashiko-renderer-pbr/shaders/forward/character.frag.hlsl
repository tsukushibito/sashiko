// Forward opaque lighting for skin and corneas in all three standard recipes.
#include "character_vertex.hlsli"
#include "uv_gradient.hlsli"
#include "direction_scale.hlsli"
#include "lod.hlsli"
#define SASHIKO_CHARACTER_LIGHTING 1
#include "pbr_lighting.hlsli"
#ifdef BISTRO_LOCAL_LIGHTS
#include "local_light_pbr.hlsli"
#endif

struct CharacterMaterial {
    float4 base;
    float4 optical;
    float4 highlight;
    uint4 flags;
};
ConstantBuffer<CharacterMaterial> face : register(b1, space0);
Texture2D<float4> albedo_map : register(t0, space1);
Texture2D<float4> detail_map : register(t1, space1);
Texture2D<float4> profile_map : register(t2, space1);
Texture2D<float4> color_map : register(t3, space1);
SamplerState albedo_sampler : register(s4, space1);
SamplerState detail_sampler : register(s5, space1);
SamplerState profile_sampler : register(s6, space1);
SamplerState color_sampler : register(s7, space1);

struct SurfaceFrame {
    float3 n;
    float3 t;
    float3 b;
    float3 view;
    float3 light;
    float2 dx;
    float2 dy;
};

struct Response {
    float3 base;
    float3 normal;
    float3 direct;
    float reflectance;
    float roughness;
    float occlusion;
};

bool has_map(uint bit) {
    return (face.flags.w & bit) != 0;
}

float3 detail_normal(SurfaceFrame f, float3 texel, float strength) {
    if (!has_map(2u)) return f.n;
    float3 local = texel * 2.0 - 1.0;
    return unit_or(f.t * local.x * strength + f.b * local.y * strength + f.n * local.z, f.n);
}

float highlight(float3 n, SurfaceFrame f, float f0, float roughness) {
    float3 h = unit_or(f.light + f.view, n);
    float nl = saturate(dot(n, f.light));
    float3 ggx = evaluate_brdf(nl, saturate(dot(n, f.view)), saturate(dot(n, h)),
        saturate(dot(f.view, h)), f0.xxx, 1.0, 0.0, roughness, 0u, 0.0);
    return ggx.r * nl * saturate(5.0 * dot(f.n, f.light));
}

#include "character_skin.hlsli"
#include "character_eye.hlsli"

float4 main(CharacterVertex input, bool front : SV_IsFrontFace) : SV_Target0 {
    SurfaceFrame f;
    UvGradient grad = material_uv_gradient(input.uv);
    f.dx = grad.dx;
    f.dy = grad.dy;
    float3 plane = unit_or(cross(ddx(input.world), ddy(input.world)), 0.0);
    if (front == ((input.controls & 32u) != 0u)) discard;
    apply_lod_coverage(input.controls >> 5u, input.pixel.xy);
    f.n = unit_or(scale_extreme_direction(input.normal), float3(0,0,1));
    float3 t = scale_extreme_direction(input.tangent.xyz);
    f.t = unit_or(t - dot(t,f.n) * f.n, float3(1,0,0));
    f.b = cross(f.n, f.t) * (input.tangent.w < 0.0 ? -1.0 : 1.0);
    f.view = unit_or(camera.light_color.w > 0.0 ? -camera.camera_forward_blend.xyz
        : camera.eye.xyz - input.world, f.n);
    f.light = unit_or(camera.light_direction.xyz, f.n);
    float3 base = albedo_map.SampleGrad(albedo_sampler, input.uv, f.dx, f.dy).rgb;
    float4 detail = detail_map.SampleGrad(detail_sampler, input.uv, f.dx, f.dy);
    float shadow;
    [branch]
    if ((input.controls & 1u) != 0u) {
        shadow = character_shadow(input.world, face.flags.z == 1u ? face.optical.x * .55 : .0015);
    } else {
        shadow = sun_visibility(input.world, f.n, f.light);
    }
    Response response;
    [branch]
    if (face.flags.z == 1u) {
        response = skin_response(input, f, base, detail, shadow);
    } else {
        response = eye_response(input, f, base, detail, shadow);
    }
    Surface surface = (Surface)0;
    surface.base_color = response.base;
    surface.normal = response.normal;
    surface.geometric_normal = f.n;
    surface.roughness = response.roughness;
    surface.sky_visibility = 1.0;
    surface.occlusion = 1.0;
    BrdfInputs brdf = make_brdf_inputs(input.world, surface);
    brdf.f0 = response.reflectance.xxx;
    float3 color = evaluate_lighting(input.world, surface, brdf, plane) * response.occlusion;
    color += camera.light_color.rgb * response.direct;
#ifdef BISTRO_LOCAL_LIGHTS
    if (camera.shadow_bias.w != 17.0 && baked_debug() == 0u && abs(camera.environment.w) < 4.0) {
        color += local_light_radiance(input.pixel.xy, input.world, surface.normal,
            f.view, brdf.f0, response.base, surface.roughness, 0u, 0.0);
    }
#endif
    return float4(clamp(color * scene_gain(camera.light_color.w), 0.0, 65504.0), 1.0);
}
