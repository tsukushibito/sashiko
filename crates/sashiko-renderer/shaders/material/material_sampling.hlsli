#include "uv_gradient.hlsli"
#include "virtual_texture.hlsli"

#ifdef BISTRO_MATERIAL_SHADOW

#include "raster_abi.hlsli"

ConstantBuffer<MaterialData> material : register(b1, space0);
Texture2D<float4> base_image : register(t0, space1);
SamplerState material_sampler : register(s4, space1);

void sample_shadow_material(float2 texcoord, bool front_facing) {
    // BLEND casts no shadow. MASK preserves its authored threshold. Texture
    // derivatives are computed before any divergent material/face discard.
    UvGradient grad = material_uv_gradient(texcoord);
    if (material.flags.x == 2u || (!front_facing && material.flags.y == 0u)) {
        discard;
    }
    if (material.flags.x == 1u) {
        float alpha = material.base_factor.a;
        [branch] if ((material.flags.w & 16u) == 0u) {
            alpha *= material_texel(base_image, material_sampler, material.flags.z >> 8u, texcoord, grad.dx, grad.dy).a;
        }
        alpha = saturate(alpha);
        if (alpha < material.metallic_roughness_occlusion_cutoff.w) {
            discard;
        }
    }
}

#else

#include "pbr_math.hlsli"
#include "raster_abi.hlsli"
#include "surface.hlsli"

#ifdef BISTRO_TRANSFORMED_DIRECTIONS
#include "direction_scale.hlsli"
#endif

ConstantBuffer<MaterialData> material : register(b1, space0);
Texture2D<float4> base_image : register(t0, space1);
Texture2D<float4> normal_image : register(t1, space1);
Texture2D<float4> orm_image : register(t2, space1);
Texture2D<float4> emissive_image : register(t3, space1);
SamplerState material_sampler : register(s4, space1);
SamplerState normal_sampler : register(s5, space1);
SamplerState orm_sampler : register(s6, space1);
SamplerState emissive_sampler : register(s7, space1);

// Test uniform factors so a partially emissive texture or AO mask cannot
// switch the indirect reflection model at adjacent texels.
#define MATERIAL_ALLOWS_LIGHTMAPPED_REFLECTION (material.metallic_roughness_occlusion_cutoff.z == 0.0 && all(material.emissive_normal_scale.rgb == 0.0))

// Shader templates with a custom material need not implement this policy.
#define BISTRO_LEAF_CARDS
void leaf_receiver(inout Surface surface, float3 plane, float3 to_eye) {
    if (surface.leaf_cluster && dot(plane, plane) > 0.0) {
        surface.geometric_normal = dot(plane, to_eye) < 0.0 ? -plane : plane;
    }
}

struct MaterialSample {
    Surface surface;
    float output_alpha;
};

// Opaque terrain uses the same four texture bindings as ordinary PBR.
// Two stacked RGBA planes hold the eight influence channels. The second
// page is the always-resident parent for distant pixels and missing edges.
void sample_terrain(float2 uv, float2 dx, float2 dy,
                    out float3 albedo, out float3 normal, out float roughness) {
    float2 local = uv * material.base_factor.xy + material.base_factor.zw;
    float2 tail = uv * material.emissive_normal_scale.xy + material.emissive_normal_scale.zw;
    float2 edge = min(local, 1.0 - local) - material.metallic_roughness_occlusion_cutoff.xx;
    float2 footprint = max(abs(dx), abs(dy)) * material.base_factor.xy;
    float fade = saturate(min(edge.x, edge.y) * 48.0) *
        saturate(2.0 - max(footprint.x, footprint.y) * material.metallic_roughness_occlusion_cutoff.z);
    float2 a = local * float2(1.0, 0.5);
    float2 b = tail * float2(1.0, 0.5);
    float4 low = lerp(emissive_image.SampleLevel(emissive_sampler, b, 0.0),
                      orm_image.SampleLevel(orm_sampler, a, 0.0), fade);
    if ((material.flags.z & 255u) == 4u) {
        albedo = low.rgb;
        normal = float3(0.0,0.0,1.0);
        roughness = 1.0;
        return;
    }
    float2 next = float2(0.0, 0.5);
    float4 high = lerp(emissive_image.SampleLevel(emissive_sampler, b + next, 0.0),
                       orm_image.SampleLevel(orm_sampler, a + next, 0.0), fade);
    float2 tile = float2(0.25, 0.5);
    // The outer 1/32 of each atlas cell repeats the opposite edge at
    // every mip. Derivatives are taken before wrapping the tile UV.
    float2 scale = tile * 0.9375;
    float2 within = frac(uv) * scale + tile * 0.03125;
    albedo = 0.0;
    normal = 0.0;
    roughness = 0.0;
    float total = 0.0;
    for (uint i = 0u; i < 8u; ++i) {
        float w = i < 4u ? low[i & 3u] : high[i & 3u];
        if (w > 0.0) {
            float2 coord = within + float2(i & 3u, i >> 2u) * tile;
            float4 packed = normal_image.SampleGrad(normal_sampler, coord, dx * scale, dy * scale);
            albedo += w * base_image.SampleGrad(material_sampler, coord, dx * scale, dy * scale).rgb;
            normal += w * (packed.xyz * 2.0 - 1.0);
            roughness += w * packed.w;
            total += w;
        }
    }
    float inv = rcp(max(total, 0.0001));
    albedo *= inv;
    normal *= inv;
    roughness = saturate(roughness * inv);
}

MaterialSample sample_material(
    float3 world_normal, float4 world_tangent, float2 texcoord, bool front_facing
#ifdef SASHIKO_COMPUTE_MATERIAL
    , float2 dx, float2 dy
#endif
#ifdef SHADOW_RECEIVER
    , float2 pixel_scale
#endif
) {
#ifndef SASHIKO_COMPUTE_MATERIAL
    // Form derivatives while every fragment/helper invocation is active. Later
    // culling/alpha discards cannot make the four texture LODs divergent.
    UvGradient grad = material_uv_gradient(texcoord);
    float2 dx = grad.dx;
    float2 dy = grad.dy;
#ifdef SHADOW_RECEIVER
    dx *= pixel_scale.x;
    dy *= pixel_scale.y;
#endif
    if (!front_facing && material.flags.y == 0u) { discard; }
#endif
    float4 base = 1.0;
    if ((material.flags.z & 255u) < 3u) {
        // Uniform per draw/dispatch. Missing maps use the exact neutral texels
        // of the standard descriptor set without issuing a texture lookup.
        base = material.base_factor;
        [branch] if ((material.flags.w & 16u) == 0u) {
            base *= material_texel(base_image, material_sampler, material.flags.z >> 8u, texcoord, dx, dy);
        }
    }
    float alpha = clamp(base.a, 0.0, 1.0);
    uint alpha_mode = material.flags.x;
#ifndef SASHIKO_COMPUTE_MATERIAL
    if ((alpha_mode == 1u && alpha < material.metallic_roughness_occlusion_cutoff.w)
        || (alpha_mode == 2u && alpha <= 0.0)) { discard; }
#endif

#ifdef SHADOW_RECEIVER
    MaterialSample result = (MaterialSample)0;
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    world_normal = scale_extreme_direction(world_normal);
#endif
    float3 geometric = unit_or(world_normal, float3(0.0, 0.0, 1.0));
    result.surface.leaf_cluster = (material.flags.w & 8u) != 0u;
    result.surface.geometric_normal = front_facing ? geometric : -geometric;
    return result;
#else
    MaterialSample result;
    result.output_alpha = alpha_mode == 2u ? alpha : 1.0;
    float3 mapped;
    result.surface.leaf_cluster = (material.flags.w & 8u) != 0u;
    result.surface.transmission = 0.0;
    [branch]
    if (result.surface.leaf_cluster) {
        // Reuse the normal binding. No ORM, emissive or transmission lookup.
        float4 detail = material_texel(normal_image, normal_sampler, material.flags.z >> 13u, texcoord, dx, dy);
        float2 xy = detail.xy * 2.0 - 1.0;
        mapped = float3(xy * material.emissive_normal_scale.w, sqrt(saturate(1.0 - dot(xy, xy))));
        result.surface.base_color = base.rgb;
        result.surface.roughness = material.metallic_roughness_occlusion_cutoff.y;
        result.surface.metallic = 0.0;
        result.surface.occlusion = lerp(1.0, saturate(detail.z), material.metallic_roughness_occlusion_cutoff.z);
        result.surface.transmission = saturate(detail.w);
        result.surface.emissive = material.emissive_normal_scale.rgb * base.rgb * result.surface.occlusion;
    } else if ((material.flags.z & 255u) >= 3u) {
        sample_terrain(texcoord, dx, dy, result.surface.base_color, mapped, result.surface.roughness);
        mapped.xy *= material.metallic_roughness_occlusion_cutoff.y;
        result.surface.metallic = 0.0;
        result.surface.occlusion = 1.0;
        result.surface.emissive = 0.0;
    } else {
        result.surface.base_color = base.rgb;
        float3 orm = 1.0;
        [branch] if ((material.flags.w & 64u) == 0u) {
            orm = material_texel(orm_image, orm_sampler, material.flags.z >> 18u, texcoord, dx, dy).rgb;
        }
        result.surface.metallic = clamp(material.metallic_roughness_occlusion_cutoff.x * orm.b, 0.0, 1.0);
        result.surface.roughness = clamp(material.metallic_roughness_occlusion_cutoff.y * orm.g, 0.0, 1.0);
        result.surface.occlusion = lerp(1.0, orm.r, clamp(material.metallic_roughness_occlusion_cutoff.z, 0.0, 1.0));
        mapped = float3(0.0, 0.0, 1.0);
        [branch] if ((material.flags.w & 32u) == 0u) {
            mapped = material_texel(normal_image, normal_sampler, material.flags.z >> 13u, texcoord, dx, dy).xyz * 2.0 - 1.0;
            if ((material.flags.z & 255u) != 0u) {
                if ((material.flags.z & 255u) == 2u) mapped.y = -mapped.y;
                mapped.z = sqrt(saturate(1.0 - dot(mapped.xy, mapped.xy)));
            }
            mapped.xy *= material.emissive_normal_scale.w;
        }
        result.surface.emissive = material.emissive_normal_scale.rgb;
        [branch] if ((material.flags.w & 128u) == 0u) {
            result.surface.emissive *= material_texel(emissive_image, emissive_sampler, material.flags.z >> 23u, texcoord, dx, dy).rgb;
        }
    }
    result.surface.diffuse_model = material.flags.w & 3u;
    result.surface.diffuse_roughness = (material.flags.w & 4u) != 0u
        ? float(material.flags.w >> 8u) / 65535.0 : result.surface.roughness;
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    // Even with bounded vertex coefficients, anisotropic transforms can
    // produce a tiny interpolated direction. Scale before normalization
    // and tangent projection, leaving the interpolated directions intact.
    world_normal = scale_extreme_direction(world_normal);
    world_tangent.xyz = scale_extreme_direction(world_tangent.xyz);
#endif
    float3 n = unit_or(world_normal, float3(0.0, 0.0, 1.0));
    result.surface.geometric_normal = front_facing ? n : -n;
    float3 t = unit_or(world_tangent.xyz - n * dot(n, world_tangent.xyz),
        abs(n.z) < 0.9 ? unit_or(cross(float3(0.0, 0.0, 1.0), n), float3(1.0, 0.0, 0.0))
                      : unit_or(cross(float3(0.0, 1.0, 0.0), n), float3(1.0, 0.0, 0.0)));
    float3 b = cross(n, t) * (world_tangent.w < 0.0 ? -1.0 : 1.0);
    n = unit_or(t * mapped.x + b * mapped.y + n * mapped.z, n);
    // An outward-facing canopy has the same lighting on both sides. Actual
    // double-sided surfaces (including glTF) still reverse the mapped normal.
    result.surface.normal = (front_facing || result.surface.leaf_cluster) ? n : -n;
    return result;
#endif
}

#endif
