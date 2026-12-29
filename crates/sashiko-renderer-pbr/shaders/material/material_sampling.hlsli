// Default entry points are reserved for typed terrain and leaf resources.
// The material compiler supplies the surface program for every graph instance.
#ifndef BISTRO_MATERIAL_SHADOW
#define SASHIKO_LEAF_CARDS
#endif
#include "sampling.hlsli"

// MaterialData.flags.w. Keep the complete high-precision and inspection
// family in lockstep with LeafMode in the typed material encoder.
static const uint LEAF_CLUSTER = 0u;
static const uint LEAF_BLADE = 1u;
static const uint LEAF_BASE_COLOR = 2u;
static const uint LEAF_NORMAL = 3u;
static const uint LEAF_ROUGHNESS = 4u;
static const uint LEAF_TRANSMISSION = 5u;
static const uint LEAF_OCCLUSION = 6u;
static const uint NEEDLE_CARD = 7u;
static const uint BRANCH_CARD = 8u;
static const uint CROWN_VIEW = 9u;

// Anchor the sample to the fan, including under wind and camera motion.
// Jittered projections resample the pattern without a per-frame noise seed.
float card_rank(float2 uv, float scale) {
    uint2 cell = uint2(floor(uv * scale));
    uint h = (cell.x * 0x9e3779b9u) ^ (cell.y * 0x85ebca6bu) ^ (uint(scale) * 0xc2b2ae35u);
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return (float(h >> 16u) + 0.5) / 65536.0;
}

bool material_covered(float alpha, float cutoff, uint kind, UvGradient g) {
    // Both atlases reserve the lower half for unresolved shoots. Their
    // alpha records projected area. Individual leaves keep their cutoff.
    if (kind != CROWN_VIEW && ((kind != NEEDLE_CARD && kind != BRANCH_CARD) || g.uv.y < 0.50))
        return saturate(alpha) >= cutoff;
    if (alpha <= 0.0 || alpha >= 1.0) return alpha >= 1.0;

    // Blend adjacent texel grids continuously as the footprint changes.
    float footprint2 = max(dot(g.dx, g.dx), dot(g.dy, g.dy));
    float level = clamp(1.0 - 0.5 * log2(max(footprint2, 1e-10)), 4.0, 11.0);
    float scale = exp2(floor(level));
    float t = frac(level);
    float v = lerp(card_rank(g.uv, scale), card_rank(g.uv, 2.0 * scale), t);

    // CDF of the weighted sum of two uniform ranks. A plain lerp would
    // bias the test towards 0.5 (losing thin tips between mip levels).
    float a = min(t, 1.0 - t);
    float x = min(v, 1.0 - v);
    float p = x < a ? x * x / max(2.0 * a * (1.0 - a), 1e-10)
                    : (x - 0.5 * a) / (1.0 - a);
    return alpha >= (v < 0.5 ? p : 1.0 - p);
}

#ifdef BISTRO_MATERIAL_SHADOW

ConstantBuffer<MaterialData> material : register(b1, space0);
Texture2D<float4> base_image : register(t0, space1);
SamplerState material_sampler : register(s4, space1);

void sample_shadow_material(float2 texcoord, bool front_facing) {
    UvGradient grad = material_uv_gradient(texcoord);
    if (!front_facing && material.flags.y == 0u) discard;
    if (material.flags.x == 1u) {
        float alpha = material.base_factor.a * material_texel(base_image, material_sampler, material.flags.z >> 8u, grad).a;
        if (!material_covered(alpha, material.metallic_roughness_occlusion_cutoff.w, material.flags.w, grad)) discard;
    }
}

#else

ConstantBuffer<MaterialData> material : register(b1, space0);
Texture2D<float4> base_image : register(t0, space1);
Texture2D<float4> normal_image : register(t1, space1);
Texture2D<float4> orm_image : register(t2, space1);
Texture2D<float4> emissive_image : register(t3, space1);
SamplerState material_sampler : register(s4, space1);
SamplerState normal_sampler : register(s5, space1);
SamplerState orm_sampler : register(s6, space1);
SamplerState emissive_sampler : register(s7, space1);

void leaf_receiver(inout Surface surface, float3 plane, float3 to_eye) {
    if (surface.leaf_cluster && dot(plane, plane) > 0.0) {
        surface.geometric_normal = dot(plane, to_eye) < 0.0 ? -plane : plane;
    }
}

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

// The two independent losses share the instance word with LOD and parity.
// Protruding tips see more of the sky above an adjoining crown.
float2 crown_cover(uint flags, float cavity) {
    float2 blocked = float2((flags >> 11u) & 127u, (flags >> 18u) & 127u) / 127.;
    return blocked * (1. - .62 * smoothstep(.61, 1., cavity));
}

MaterialSample sample_material(
    float3 world_normal, float4 world_tangent, float2 texcoord, bool front_facing, uint flags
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
#ifdef SHADOW_RECEIVER
    grad.dx *= pixel_scale.x;
    grad.dy *= pixel_scale.y;
#endif
    if (!front_facing && material.flags.y == 0u) { discard; }
#else
    UvGradient grad = {texcoord, dx, dy};
#endif
#ifdef SASHIKO_LEAF_SURFACE
    const bool leaf = true;
#else
    bool leaf = material.flags.x == 1u;
#endif
    // LeafMode::fill selects the legal atlas family before recording.
    // Leave unrelated forward and visibility programs unchanged.
#ifdef SASHIKO_CROWN_SURFACE
#define SASHIKO_LEAF_MODE (material.flags.w == CROWN_VIEW ? CROWN_VIEW : BRANCH_CARD)
#elif defined(SASHIKO_LEAF_SURFACE)
#define SASHIKO_LEAF_MODE (material.flags.w & LEAF_BLADE)
#else
#define SASHIKO_LEAF_MODE material.flags.w
#endif
    float4 base = 1.0;
    [branch] if (leaf) {
        base = material.base_factor * material_texel(base_image, material_sampler, material.flags.z >> 8u, grad);
#ifndef SASHIKO_COMPUTE_MATERIAL
        if (!material_covered(base.a, material.metallic_roughness_occlusion_cutoff.w, SASHIKO_LEAF_MODE, grad)) discard;
#endif
    }
#ifdef SHADOW_RECEIVER
    MaterialSample result = (MaterialSample)0;
    float3 geometric = material_geometric_normal(world_normal);
    result.surface.leaf_cluster = leaf;
    result.surface.geometric_normal = front_facing ? geometric : -geometric;
    return result;
#else
    MaterialSample result = (MaterialSample)0;
    result.output_alpha = 1.0;
    float3 mapped;
    result.surface.leaf_cluster = leaf;
    result.surface.transmission = 0.0;
    MaterialFrame frame = material_frame(world_normal, world_tangent, true);
    [branch]
    if (result.surface.leaf_cluster) {
        // The canopy recipe needs only the two leaf textures.
        float4 detail = material_texel(normal_image, normal_sampler, material.flags.z >> 13u, grad);
        mapped = unpack_normal(detail.xyz, material.emissive_normal_scale.w, 1u);
        result.surface.base_color = base.rgb;
        result.surface.roughness = material.metallic_roughness_occlusion_cutoff.y;
        result.surface.metallic = 0.0;
        result.surface.occlusion = lerp(1.0, saturate(detail.z), material.metallic_roughness_occlusion_cutoff.z);
        result.surface.transmission = saturate(detail.w);
        // The editor also uses these bindings for opaque trial soil.
        // Generated blades carry an explicit organ tag in meadow_surface.
        if (SASHIKO_LEAF_MODE == LEAF_BLADE && detail.w > 0.) result.surface.grass_kind = GRASS_LEAF;
        if (SASHIKO_LEAF_MODE == NEEDLE_CARD) {
            float4 axes = material_texel(orm_image, orm_sampler, material.flags.z >> 18u, grad);
            result.surface.needle = float4(axes.xyz*2.-1.,axes.w);
            result.surface.roughness = .68;
        } else if (SASHIKO_LEAF_MODE == BRANCH_CARD || SASHIKO_LEAF_MODE == CROWN_VIEW) {
            bool stand = SASHIKO_LEAF_MODE == CROWN_VIEW;
            result.surface.woodland = stand ? 2u : 1u;
            // Use the dry, outward normal. Neither the camera-facing side
            // nor today's sun direction determines which leaves catch rain.
            // A whole-crown view represents a distribution of inclinations.
            float up = frame.t.y * mapped.x + frame.b.y * mapped.y + frame.n.y * mapped.z;
            float catchment = stand ? .65 : saturate(.6 + .7 * up);
            float cavity = result.surface.occlusion;
            float sky = (1. - crown_cover(flags, cavity).x) * smoothstep(.32, .92, cavity);
            // Some water reaches the underside by runoff and wind.
            float film = material.metallic_roughness_occlusion_cutoff.x
                       * lerp(.32, 1., catchment * lerp(.35, 1., sky));
            result.surface.base_color *= 1. - .22 * film;
            // Lignified stems transmit almost no light. Their rougher
            // rind retains more relief under a water film than a leaf.
            float leafiness = smoothstep(.016, .092, detail.w);
            float spray = lerp(lerp(.88, .60, film), lerp(.73, .38, film), leafiness);
            result.surface.roughness = stand ? lerp(.84, .60, film) : spray;
            mapped.xy *= 1.0 - (stand ? .07 : .17) * film;
        } else if (SASHIKO_LEAF_MODE != LEAF_CLUSTER) {
            float3 orm = material_texel(orm_image, orm_sampler, material.flags.z >> 18u, grad).rgb;
            float wet = saturate(material.metallic_roughness_occlusion_cutoff.x * orm.b);
            result.surface.roughness = lerp(orm.g, max(0.14, orm.g * 0.34), wet);
            result.surface.base_color *= lerp(1., 0.73, wet);
            mapped.xy *= lerp(1., 0.7, wet);
        }
        result.surface.emissive = material.emissive_normal_scale.rgb * result.surface.base_color * result.surface.occlusion;
    } else {
        sample_terrain(texcoord, grad.dx, grad.dy, result.surface.base_color, mapped, result.surface.roughness);
        mapped.xy *= material.metallic_roughness_occlusion_cutoff.y;
        result.surface.metallic = 0.0;
        result.surface.occlusion = 1.0;
        result.surface.emissive = 0.0;
    }
    result.surface.diffuse_roughness = result.surface.roughness;
    result.surface.geometric_normal = front_facing ? frame.n : -frame.n;
    float3 n = material_world(frame, mapped);
    // An outward-facing canopy has the same lighting on both sides.
    bool crown = SASHIKO_LEAF_MODE == LEAF_CLUSTER || result.surface.woodland != 0u;
    result.surface.normal = (front_facing || (result.surface.leaf_cluster && crown)) ? n : -n;
    if (leaf && SASHIKO_LEAF_MODE == NEEDLE_CARD) {
        // The card TBN is the bake frame, independent of its crease.
        // Use the branch envelope for low frequencies, never specularly
        // light the whole sheet. The actual plane still biases shadows.
        float3 d = result.surface.needle.xyz;
        result.surface.needle.xyz = frame.t*d.x + frame.b*d.y + frame.n*d.z;
        float3 envelope = float3(0.,.80,0.) - frame.b*.52 + frame.n*.17;
        result.surface.normal = unit_or(envelope + frame.t*mapped.x + frame.b*mapped.y, n);
    } else if (leaf && SASHIKO_LEAF_MODE >= LEAF_BASE_COLOR && SASHIKO_LEAF_MODE <= LEAF_OCCLUSION) {
        float3 debug_color = result.surface.base_color;
        if (SASHIKO_LEAF_MODE == LEAF_NORMAL) debug_color = result.surface.normal * 0.5 + 0.5;
        if (SASHIKO_LEAF_MODE == LEAF_ROUGHNESS) debug_color = result.surface.roughness.xxx;
        if (SASHIKO_LEAF_MODE == LEAF_TRANSMISSION) debug_color = result.surface.transmission.xxx;
        if (SASHIKO_LEAF_MODE == LEAF_OCCLUSION) debug_color = result.surface.occlusion.xxx;
        result.surface.emissive = debug_color;
        result.surface.base_color = 0.;
        result.surface.transmission = 0.;
    }
    return result;
#endif
#undef SASHIKO_LEAF_MODE
}

#endif
