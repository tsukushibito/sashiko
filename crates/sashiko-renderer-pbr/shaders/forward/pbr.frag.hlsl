#ifndef SASHIKO_COMPUTE_MATERIAL
#include "lod.hlsli"
#endif
#ifndef RENDERER_MATERIAL_INCLUDE
#define RENDERER_MATERIAL_INCLUDE "material_sampling.hlsli"
#endif
#include RENDERER_MATERIAL_INCLUDE
#include "pbr_lighting.hlsli"
#if defined(SASHIKO_LEAF_CARDS) && defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_COMPUTE_MATERIAL) && !defined(SASHIKO_NO_TANGENT) && !defined(SASHIKO_NO_UV0)
#include "meadow_water.hlsli"
#endif

#if defined(BISTRO_LOCAL_LIGHTS)
#include "local_light_pbr.hlsli"
#endif

#include "lightmap.hlsli"
#ifdef FROXEL_BLEND
#define FROXEL_VIEW b6,space2
#define FROXEL_TEXTURE t7,space2
#define FROXEL_SAMPLER environment_sampler
#include "froxel_transfer.hlsli"
#endif
struct PixelInput {
    BISTRO_LOCATION(0) float3 world_position : TEXCOORD0;
    BISTRO_LOCATION(1) float3 world_normal : TEXCOORD1;
#ifndef SASHIKO_NO_TANGENT
    BISTRO_LOCATION(2) float4 world_tangent : TEXCOORD2;
#endif
#ifndef SASHIKO_NO_UV0
    BISTRO_LOCATION(3) float2 texcoord : TEXCOORD3;
#endif
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    // Keep this ahead of SV_Position, as in the vertex output. DXIL links
    // position and the mirror flag at the registers assigned by this order.
    BISTRO_LOCATION(4) nointerpolation uint mirrored : TEXCOORD4;
#endif
#ifndef SASHIKO_RECEIVER
    BISTRO_LOCATION(5) float2 lightmap_uv : TEXCOORD5;
#endif
    BISTRO_LOCATION(6) nointerpolation uint lightmap_slot : TEXCOORD6;
#ifdef SASHIKO_UV1
    BISTRO_LOCATION(7) float2 uv1 : TEXCOORD7;
#endif
#if BISTRO_LOCAL_LIGHTS == 2 || defined(INDIRECT_SHADOW) || defined(BISTRO_TRANSFORMED_DIRECTIONS)
    float4 pixel : SV_Position;
#endif
    bool front_facing : SV_IsFrontFace;
};

#ifdef SASHIKO_COMPUTE_MATERIAL
// The raster pass has already applied sidedness, masks and LOD coverage.
struct Gradients {
#ifdef SASHIKO_TRIPLANAR
    float3 world_dx;
    float3 world_dy;
#endif
    float3 plane;
    float4 primary;
    float4 secondary;
    float4 lightmap;
    float2 depth;
};
#ifdef POST_SURFACE
ShadedPixel shade_visible(PixelInput input, Gradients grad) {
#else
float4 shade_visible(PixelInput input, Gradients grad) {
#endif
    float3 receiver_plane = grad.plane;
    float4 lightmap_grad = grad.lightmap;
    float2 depth_slope = grad.depth;
#else
#ifdef POST_SURFACE
ShadedPixel main(PixelInput input) {
#else
float4 main(PixelInput input) : SV_Target0 {
#endif
#if !defined(SHADOW_RECEIVER) || defined(SASHIKO_LEAF_CARDS)
    float3 receiver_plane = unit_or(cross(ddx(input.world_position), ddy(input.world_position)), float3(0,0,0));
#endif
#ifdef SHADOW_HALF_RESOLVE
    float2 depth_slope = float2(ddx(input.pixel.z), ddy(input.pixel.z));
#endif
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    input.front_facing = input.front_facing != ((input.mirrored & 1u) != 0u);
#endif
#ifndef SASHIKO_RECEIVER
    UvGradient lightmap = material_uv_gradient(input.lightmap_uv);
    float4 lightmap_grad = float4(lightmap.dx, lightmap.dy);
#endif
#endif
#ifdef SASHIKO_GRAPH
#ifdef SASHIKO_NO_UV0
    UvGradient uv0 = (UvGradient)0;
#elif defined(SASHIKO_COMPUTE_MATERIAL)
    UvGradient uv0 = {input.texcoord, grad.primary.xy,grad.primary.zw};
#else
    UvGradient uv0 = material_uv_gradient(input.texcoord);
#endif
#if defined(SASHIKO_UV1) && defined(SASHIKO_COMPUTE_MATERIAL)
    UvGradient uv1 = {input.uv1,grad.secondary.xy,grad.secondary.zw};
#elif defined(SASHIKO_UV1)
    UvGradient uv1 = material_uv_gradient(input.uv1);
#else
    UvGradient uv1 = uv0;
#endif
#ifdef SHADOW_RECEIVER
    float2 scale = ceil(shadow_texel(0u, 1u).zw * 0.5) / shadow_texel(0u, 1u).zw;
    uv0.dx *= scale.x;
    uv0.dy *= scale.y;
    uv1.dx *= scale.x;
    uv1.dy *= scale.y;
#endif
#ifdef SASHIKO_RECEIVER
    graph_coverage(uv0,uv1,input.front_facing);
    MaterialSample sampled = (MaterialSample)0;
    float3 geometric = unit_or(scale_extreme_direction(input.world_normal),float3(0.,0.,1.));
    sampled.surface.geometric_normal = input.front_facing ? geometric : -geometric;
#else
    float3 view = unit_or(camera.light_color.w > 0. ? -camera.camera_forward_blend.xyz
        : camera.eye.xyz-input.world_position, float3(0.,0.,1.));
#ifdef SASHIKO_NO_TANGENT
    float4 tangent = float4(1.,0.,0.,1.);
#else
    float4 tangent = input.world_tangent;
#endif
#ifdef SASHIKO_TRIPLANAR
#ifdef SASHIKO_COMPUTE_MATERIAL
    float3 world_dx = grad.world_dx, world_dy = grad.world_dy;
#else
    float3 world_dx = ddx(input.world_position), world_dy = ddy(input.world_position);
#endif
    MaterialSample sampled = graph_sample(input.world_normal,tangent,uv0,uv1,input.front_facing,view,
        input.world_position,world_dx,world_dy);
#else
    MaterialSample sampled = graph_sample(input.world_normal,tangent,uv0,uv1,input.front_facing,view);
#endif
#endif
#else
    uint instance_flags = 0u;
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_COMPUTE_MATERIAL)
    instance_flags = input.mirrored;
#endif
    MaterialSample sampled = sample_material(
        input.world_normal, input.world_tangent, input.texcoord, input.front_facing, instance_flags
#ifdef SASHIKO_COMPUTE_MATERIAL
        ,grad.primary.xy,grad.primary.zw
#endif
#ifdef SHADOW_RECEIVER
        , ceil(shadow_texel(0u, 1u).zw * 0.5) / shadow_texel(0u, 1u).zw
#endif
    );
#endif
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_COMPUTE_MATERIAL)
#ifdef SASHIKO_LEAF_CARDS
    apply_lod_coverage(input.mirrored & 1023u, input.pixel.xy);
#else
    apply_lod_coverage(input.mirrored, input.pixel.xy);
#endif
#endif
    Surface surface = sampled.surface;
#ifdef SASHIKO_LEAF_CARDS
#if defined(BISTRO_TRANSFORMED_DIRECTIONS) && !defined(SASHIKO_COMPUTE_MATERIAL) && !defined(SASHIKO_NO_TANGENT) && !defined(SASHIKO_NO_UV0)
    meadow_surface(surface, input.mirrored, input.texcoord);
#endif
    leaf_receiver(surface, receiver_plane, camera.light_color.w > 0.0
        ? -camera.camera_forward_blend.xyz : camera.eye.xyz - input.world_position);
#else
    surface.leaf_cluster = false;
    surface.transmission = 0.0;
#endif
#ifdef SHADOW_RECEIVER
    if (input.lightmap_slot == 0u) discard;
    return half_receiver(input.world_position, surface.geometric_normal, input.pixel.xyz);
#else
#if defined(SASHIKO_DIAG_MINIMAL)
    float3 color = 0.32;
#elif defined(SASHIKO_DIAG_UNLIT)
    // Consume the material projection even without lighting or auxiliary targets.
    float3 color = surface.base_color * surface.occlusion + surface.emissive
        + 0.01 * (abs(surface.normal) + surface.roughness + material_projection().f0);
#else
    // A baked receiver clears diffuse occlusion after adding its lightmap.
    // Preserve the material's own opening for indirect reflections.
    BrdfInputs brdf = make_brdf_inputs(input.world_position, surface);
    apply_lightmap(surface,input.lightmap_slot,input.front_facing,input.lightmap_uv, lightmap_grad, input.world_position
#ifdef INDIRECT_SHADOW
        , input.pixel.xyz
#ifdef SHADOW_HALF_RESOLVE
        , depth_slope
#endif
#endif
    );
    float3 color = evaluate_lighting(input.world_position, surface, brdf, receiver_plane);
#if defined(BISTRO_LOCAL_LIGHTS)
#if BISTRO_LOCAL_LIGHTS == 2
    float2 pixel_center = input.pixel.xy;
#else
    float2 pixel_center = 0.0;
#endif
    if (camera.shadow_bias.w != 17.0 && baked_debug() == 0u && abs(camera.environment.w) < 4.0) color += local_light_radiance(
        pixel_center, input.world_position, surface.normal, brdf.view, brdf.f0, brdf.diffuse_color, surface.roughness, surface.diffuse_model, surface.diffuse_roughness);
#endif
#endif
    // The ideal low-roughness peak may exceed binary16's finite range. Preserve
    // finite linear target values; final SDR clamping remains a separate pass.
    float4 hdr = float4(clamp(color * scene_gain(camera.light_color.w), 0.0, 65504.0), sampled.output_alpha);
#ifdef FROXEL_BLEND
    float4 clip = mul(float4(input.world_position,1.),camera.view_projection);
    float2 fog_uv_at_pixel = clip.xy/max(clip.w,1.e-6)*0.5+0.5;
    hdr.rgb = fog_surface(hdr.rgb,fog_uv_at_pixel,clip.w,false);
#endif
#ifdef SASHIKO_QUALITY
    ShadedPixel out_pixel = shaded_pixel(hdr,surface);
#ifdef BISTRO_TRANSFORMED_DIRECTIONS
    uint index = input.lightmap_slot;
    out_pixel.token = float4(uint4(index, index >> 8, index >> 16, index >> 24) & 255u) / 255.;
#endif
    return out_pixel;
#elif defined(POST_SURFACE)
    return shaded_pixel(hdr,surface);
#else
    return hdr;
#endif
#endif
}

#ifdef SASHIKO_COMPUTE_MATERIAL
#include "shade_visible.hlsli"
#endif
