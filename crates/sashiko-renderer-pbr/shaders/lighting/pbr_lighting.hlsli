#include "pbr_math.hlsli"
#include "raster_abi.hlsli"
#include "surface.hlsli"

ConstantBuffer<CameraData> camera : register(b0, space0);
Texture2D<float4> irradiance_image : register(t0, space2);
Texture2D<float4> reflection_image : register(t1, space2);
Texture2D<float4> brdf_image : register(t2, space2);
SamplerState environment_sampler : register(s3, space2);
Texture2D<float> shadow_image0 : register(t0, space3);
Texture2D<float4> shadow_image1 : register(t1, space3);
Texture2D<float4> shadow_image2 : register(t2, space3);
Texture2D<float4> shadow_image3 : register(t3, space3);
SamplerComparisonState shadow_sampler : register(s4, space3);

#include "probe_volume.hlsli"
#include "reflection_probes.hlsli"

// Processed environment is top-origin lat-long. Rotate a world direction by
// inverse source yaw; U wraps while V clamps, including the pole texels.
float2 environment_uv(float3 direction) {
    float c = cos(camera.environment.y);
    float s = sin(camera.environment.y);
    float3 d = float3(c * direction.x - s * direction.z, direction.y,
                      s * direction.x + c * direction.z);
    // Longitude is arbitrary at a pole. Avoid atan2(0, 0).
    float u = dot(d.xz, d.xz) > 1e-20 ? frac(0.5 + atan2(d.z, d.x) / (2.0 * PI)) : 0.5;
    return float2(u, acos(clamp(d.y, -1.0, 1.0)) / PI);
}

float shadow_depth(uint cascade, float2 uv) {
    // CSM preserves its point-sampled comparison at normalized coordinates,
    // including the right and bottom edges at uv == 1.
    uint2 size;
    if (cascade == 0u) shadow_image0.GetDimensions(size.x, size.y);
    else if (cascade == 1u) shadow_image1.GetDimensions(size.x, size.y);
    else if (cascade == 2u) shadow_image2.GetDimensions(size.x, size.y);
    else shadow_image3.GetDimensions(size.x, size.y);
    int3 texel = int3(min(uint2(saturate(uv) * size), size - 1), 0);
    if (cascade == 0u) return shadow_image0.Load(texel);
    if (cascade == 1u) return shadow_image1.Load(texel).r;
    if (cascade == 2u) return shadow_image2.Load(texel).r;
    return shadow_image3.Load(texel).r;
}

float cascade_visibility(uint cascade, float3 position, float3 geometric_normal, float3 light) {
    cascade = min(cascade, 3u);
    float slope = 1.0 - max(dot(geometric_normal, light), 0.0);
    float texel_world = camera.shadow_texel_world[cascade];
    float3 receiver = position + geometric_normal *
        (texel_world * camera.shadow_bias.z * slope);
    float4 clip = mul(float4(receiver, 1.0), camera.shadow_view_projection[cascade]);
    // Orthographic matrices have w=1. Guard the trusted shader's arithmetic for
    // any finite payload accepted by the generic UBO API as well.
    if (!(clip.w > 1e-20)) { return 1.0; }
    float3 ndc = clip.xyz / clip.w;
    // The camera matrices use top-left logical clip coordinates for both APIs.
    float2 uv = ndc.xy * 0.5 + 0.5;
    if (any(uv < 0.0) || any(uv > 1.0) || ndc.z < 0.0 || ndc.z > 1.0) { return 1.0; }
    float depth_bias = texel_world * camera.shadow_depth_scale[cascade] *
        (camera.shadow_bias.x + camera.shadow_bias.y * slope);
    float reference = ndc.z - depth_bias;
    uint2 extent;
    shadow_image0.GetDimensions(extent.x, extent.y);
    float2 texel = 1.0 / float2(extent);
    float visible = 0.0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            float2 tap = uv + float2(x, y) * texel;
            // Samples outside the shadow frustum are lit, rather than an
            // implicit black border or an extended edge caster.
            if (any(tap < 0.0) || any(tap > 1.0)) {
                visible += 1.0;
            } else {
                visible += reference <= shadow_depth(cascade, tap) ? 1.0 : 0.0;
            }
        }
    }
    return visible / 9.0;
}

#include "virtual_shadow_math.hlsli"

// VSM and CSM use the same four image bindings and camera block. In VSM
// mode, slots 0 and 1 carry the D32 atlas and packed 128x128x8 page table.
int2 virtual_origin(uint level) {
    return asint(camera.shadow_view_projection[1 + level / 4][level % 4].xy);
}
uint virtual_page_entry(uint level, uint2 page) {
    float4 entries = shadow_image1.Load(int3(page.x / 4, level * 128 + page.y, 0));
    return uint(entries[page.x % 4]);
}
float virtual_compare(float2 uv, float reference) {
    return shadow_image0.SampleCmpLevelZero(shadow_sampler, uv, reference);
}

#ifdef SASHIKO_QUALITY
static float4 quality_sun = float4(1., 0., 0., 0.);
#endif
#define SASHIKO_HEIGHT_MAP shadow_image2
#include "distant_sun.hlsli"
#include "virtual_shadow_lookup.hlsli"
float sun_visibility(float3 position, float3 geometric_normal, float3 light) {
    if (!(camera.environment.w > 0.0)) { return 1.0; }
    if (camera.shadow_splits.w < 0.0) {
        uint2 atlas_size, table_size;
        shadow_image0.GetDimensions(atlas_size.x, atlas_size.y);
        shadow_image1.GetDimensions(table_size.x, table_size.y);
        if (any(atlas_size != 4096) || any(table_size != uint2(32, 1024))) return 1.0;
        return virtual_visibility(position, geometric_normal, float4(camera.eye.xyz, -camera.shadow_splits.w),
            camera.shadow_view_projection[0][0], camera.shadow_view_projection[0][1].xyz,
            camera.shadow_view_projection[0][2], camera.shadow_view_projection[0][3]);
    }
    float distance = dot(position - camera.eye.xyz, camera.camera_forward_blend.xyz);
    if (distance < camera.eye.w || distance > camera.shadow_splits.w) { return 1.0; }
    uint cascade = distance <= camera.shadow_splits.x ? 0u :
        (distance <= camera.shadow_splits.y ? 1u : (distance <= camera.shadow_splits.z ? 2u : 3u));
    float visible = cascade_visibility(cascade, position, geometric_normal, light);
    float start = cascade == 0u ? camera.eye.w : camera.shadow_splits[max(cascade, 1u) - 1u];
    float end = camera.shadow_splits[cascade];
    float width = max((end - start) * clamp(camera.camera_forward_blend.w, 0.0, 1.0), 1e-6);
    float weight = clamp((distance - (end - width)) / width, 0.0, 1.0);
    if (weight > 0.0) {
        float next = cascade < 3u ? cascade_visibility(cascade + 1u, position, geometric_normal, light) : 1.0;
        visible = lerp(visible, next, weight);
    }
#ifdef SASHIKO_QUALITY
    quality_sun = float4(visible, float(cascade), weight, 1.);
#endif
    return visible;
}

struct BrdfInputs {
    float3 view;
    float3 f0;
    float3 diffuse_color;
    float material_visibility;
};

BrdfInputs make_brdf_inputs(float3 position, Surface surface) {
    BrdfInputs result;
    float3 to_eye = camera.light_color.w > 0.0
        ? -camera.camera_forward_blend.xyz : camera.eye.xyz - position;
    result.view = unit_or(to_eye, surface.normal);
#ifdef SASHIKO_GRAPH_LIGHTING
    result.f0 = material_projection().f0;
#else
    result.f0 = lerp(0.04, surface.base_color, surface.metallic);
#endif
    result.diffuse_color = surface.base_color * (1.0 - surface.metallic);
    result.material_visibility = surface.occlusion;
    return result;
}

// Local cavities block grazing reflections more than normal ones. Approximate
// their opening with a linear ramp in projected solid angle (sin² elevation).
// Its cosine-weighted mean is the material visibility. Broad lobes approach
// that mean. A perturbed normal on a solid must not see through its horizon.
float specular_visibility(float opening, float elevation, float roughness) {
    float a = saturate(opening);
    float h = saturate(elevation);
    float slope = a * (1. - a) * (1. - roughness * roughness);
    float horizon = saturate(1. + elevation);
    return (a + slope * (2. * h * h - 1.)) * horizon * horizon;
}

#ifdef POST_SURFACE
// Capture only indirect terms. A later screen-space pass subtracts at most
// the already shaded diffuse and replaces the actual probe contribution.
struct ShadedPixel {
    float4 hdr : SV_Target0;
    float4 normal : SV_Target1;
    float4 diffuse : SV_Target2;
#ifdef SASHIKO_QUALITY
    float4 token : SV_Target3;
    float4 sun : SV_Target4;
#endif
#if POST_SURFACE == 2
    float4 specular : SV_Target3;
#endif
};
static float3 post_diffuse=0.;
static float3 post_specular=0.;
static float post_response=0.;
ShadedPixel shaded_pixel(float4 hdr,Surface s){
    float gain=scene_gain(camera.light_color.w);
    ShadedPixel o;
    o.hdr=hdr;
    o.normal=float4(s.normal,s.roughness);
    o.diffuse=float4(clamp(post_diffuse*gain,0.,65504.),s.occlusion);
#ifdef SASHIKO_QUALITY
    o.token=0.;
    o.sun=quality_sun;
#endif
#if POST_SURFACE == 2
    o.specular=float4(clamp(post_specular*gain,0.,65504.),post_response);
#endif
    return o;
}
#endif
float3 evaluate_lighting(float3 position, Surface surface, BrdfInputs brdf_inputs, float3 receiver_plane) {
    float3 n = surface.normal;
    if (baked_debug()>0u) {
        if(surface.occlusion==0.0)return surface.emissive;
        float3 value=probe_irradiance(position,n,surface.geometric_normal,baked_blend());
        return baked_debug()==1u ? value/PI : value;
    }
    float3 v = brdf_inputs.view;
    float3 l = unit_or(camera.light_direction.xyz, n);
    float3 h = unit_or(v + l, n);
    float nl = max(dot(n, l), 0.0);
    float signed_nv = dot(n, v);
    float nv = max(signed_nv, 0.0);
    float nh = max(dot(n, h), 0.0);
    float vh = max(dot(v, h), 0.0);
    float3 f0 = brdf_inputs.f0;
    float3 diffuse_color = brdf_inputs.diffuse_color;
    float roughness = surface.roughness;
    float f90 = 1.;
#ifdef SASHIKO_LEAF_CARDS
    float needle_through = 0.;
    if (surface.needle.w > 0.) {
        // Integrate Lambertian reflection over a visible round section.
        // The projected beam vanishes along the needle and peaks across it.
        // Approximate (sin(a)+(PI-a)*cos(a))/4 by a quadratic in cos(a).
        float3 axis = surface.needle.xyz;
        float coherence = saturate(dot(axis,axis));
        axis *= rsqrt(max(1.e-6,coherence));
        float axial = dot(axis,l);
        float radial = sqrt(saturate(1.-axial*axial));
        float3 eye = v-axis*dot(axis,v);
        float cosine = clamp(dot(eye,l)*rsqrt(max(1.e-5,dot(eye,eye)*radial*radial)),-1.,1.);
        float projected = radial*(.25+cosine*(.393+.143*cosine));
        // Several unrelated needles in a distant pixel have no preferred
        // axis. Retain a broad phase response as their directions cancel.
        float phase = lerp(.30+.20*dot(v,l),projected,coherence);
        float back = lerp(saturate(-dot(v,l)),radial*saturate(-cosine),coherence);
        nl = lerp(nl,phase*(1.-.30*surface.transmission),surface.needle.w);
        // The mean visible arc of a cylindrical needle is front facing
        // even if the baked normal of its ribbon is nearly tangential.
        // Integrate N.V over that arc for the grazing specular response.
        float section = sqrt(saturate(1.-dot(v,axis)*dot(v,axis)));
        nv = lerp(nv, max(nv, lerp(.58, .7854*section, coherence)), surface.needle.w);
        needle_through = surface.transmission*back*(.38+.42*back);
    }
    bool blade = surface.grass_kind != 0u;
    bool plume = surface.grass_kind == GRASS_PLUME;
    if (surface.woodland != 0u) {
        // A two-sided spray keeps its outward normal for transmission.
        // Integrate its unsigned viewing cosine over the leaf inclinations.
        // Clamping before squaring makes every reverse face grazing.
        bool clump = surface.woodland == 2u;
        float cone = clump ? .47 : .36;
        nv = sqrt(lerp(cone * cone, 1., saturate(signed_nv * signed_nv)));
        float cosine = dot(n, l);
        nl = .5 * (cosine + sqrt(cosine * cosine + cone * cone));
        diffuse_color *= 1. - .24 * surface.transmission;
        // The cavity term accounts for light lost inside each lobe,
        // not the visibility of a particular sun direction.
        float pore = lerp(.21, 1., surface.occlusion);
        nl *= clump ? pore : lerp(1., pore, .6);
        // Fresnel tends to unity on a smooth sheet at grazing
        // incidence. Only a fraction of a spray can reflect in that
        // direction. Wet individual leaves keep the sharper response.
        f90 = lerp(clump ? .36 : .78, clump ? .12 : .22, smoothstep(.31,.73,roughness));
        f0 *= clump ? .51 : .79;
    }
    if (blade) {
        // A waxy blade transmits part of its diffuse response. A panicle
        // has air gaps and scatters through several layers of pale fibres.
        // Keep the transmission colour independent of the reflected share.
        diffuse_color *= 1. - surface.transmission * (plume ? .46 : .30);
        // At grazing angles a filtered canopy normal can point away from
        // the eye. Integrate over a small cone instead of using N.V = 0
        // as the GGX visibility and the prefiltered environment lookup.
        // Include the narrow bend around the midrib. The two halves
        // of a folded blade do not go dark at the same angle.
        float tilt = dot(n,l);
        if (!plume) nl = .49 * (tilt + sqrt(tilt*tilt + .255*.255));
        float cone = plume ? .36 : .235;
        f90=lerp(1., plume ? .17 : .42, smoothstep(.24,.57,roughness));
        nv = sqrt(lerp(cone * cone, 1., saturate(nv * nv)));
    }
#endif
#ifndef SASHIKO_GRAPH_LIGHTING
    float3 direct_brdf = evaluate_brdf(nl, nv, nh, vh, f0, f90, diffuse_color, roughness, surface.diffuse_model, surface.diffuse_roughness);
#endif
    float environment_strength = max(camera.environment.x, 0.0);
    float3 indirect = 0.0;
    [branch]
    if (camera.shadow_bias.w != 18.0 && (environment_strength > 0.0 || camera.shadow_bias.w >= 1.0 || abs(camera.environment.w) >= 2.0)) {
        float3 irradiance;
        float3 ambient_n = n;
#ifdef SASHIKO_LEAF_CARDS
        if ((blade && !plume) || surface.woodland != 0u) {
            // A translucent ribbon gathers diffuse sky light on both
            // sides. Use a single upward-weighted irradiance lookup for
            // the average. Keep the geometric bias and specular lobe.
            ambient_n = unit_or(lerp(n, float3(0.,1.,0.), .67 * surface.transmission), n);
        }
#endif
        float3 reflected = reflect(-v, n);
        float4 scene_reflection = 0.0;
        bool ddgi = camera.shadow_bias.w == 16.0 || camera.shadow_bias.w == 17.0;
        [branch]
        if (ddgi) {
#ifdef SASHIKO_DIAG_NO_DDGI
            irradiance = 0.;
#else
            irradiance = PI * ddgi_lighting(position, ambient_n, surface.geometric_normal,
                                            environment_sampler, reflected, roughness, scene_reflection);
#endif
        } else if (camera.shadow_bias.w >= 1.0) {
            irradiance = surface.occlusion > 0.0 ? probe_irradiance(position, ambient_n, surface.geometric_normal, baked_blend()) : 0.0;
        } else {
            irradiance = irradiance_image.SampleLevel(environment_sampler, environment_uv(ambient_n), 0.0).rgb;
        }
        float reflection_lod = roughness * max(camera.environment.z, 0.0);
        float3 prefiltered = reflection_image.SampleLevel(
            environment_sampler, environment_uv(reflected), reflection_lod).rgb * surface.sky_visibility;
        // BRDF and environment share one sampler. Explicit LOD0 and
        // half-texel interior UVs implement LUT clamp.
        float2 lut_size = texture_size(brdf_image);
        float2 lut_uv = clamp(float2(nv, roughness), 0.5 / lut_size, 1.0 - 0.5 / lut_size);
        float2 brdf = brdf_image.SampleLevel(environment_sampler, lut_uv, 0.0).rg;
        // Approximate broad sky and bounce illumination on both sides
        // with one irradiance lookup. The transmitted share still reaches
        // the viewer, so only directional light splits the two lobes.
        float3 indirect_diffuse = irradiance * brdf_inputs.diffuse_color / PI * surface.occlusion;
#ifdef SASHIKO_GRAPH_LIGHTING
        float3 split_sum = f0 * brdf.x + material_projection().f90 * brdf.y;
#else
        float3 split_sum = f0 * brdf.x + f90 * brdf.y;
#endif
        // Keep the same receiver response for environment, probes and SSR.
        // Thin clusters see both sides; their raster plane only biases shadows.
        float elevation = surface.leaf_cluster ? nv : dot(surface.geometric_normal, reflected);
        float access = specular_visibility(brdf_inputs.material_visibility, elevation, roughness);
#ifdef SASHIKO_LEAF_CARDS
        // The blade model already accounts for its unresolved neighbours.
        if (blade) access = 1. - .36 * surface.overhead;
#endif
        split_sum *= access;
        if (camera.shadow_bias.w == 17.0)
            return indirect_diffuse + scene_reflection.rgb * split_sum;
        float3 reflection_fallback = prefiltered * environment_strength * (1.0-scene_reflection.a) + scene_reflection.rgb;
        float3 indirect_specular = prefiltered * split_sum;
        indirect = camera.shadow_bias.w >= 1.0
            ? indirect_diffuse + reflection_fallback * split_sum
            : (indirect_diffuse + indirect_specular) * environment_strength;
        float probe_parameter = abs(camera.environment.w);
        if (probe_parameter >= 2.0) {
            float3 weights;
            float3 facing_plane = dot(receiver_plane, v) < 0.0 ? -receiver_plane : receiver_plane;
            float3 radiance = local_specular(position, facing_plane, reflected, roughness,
                reflection_fallback, probe_parameter, weights);
            if (probe_parameter >= 6.0) return radiance;
            if (probe_parameter >= 4.0) return weights;
            if (surface.lightmapped_reflection) {
                // Broad GGX lobes approach a cosine convolution in the split-sum
                // prefilter. Limit excess displaced-probe/sky energy using
                // irradiance measured at this receiver. Retain sharp reflections.
                float mix = smoothstep(0.25, 0.80, roughness) * lerp(sqrt(roughness), 1.0, nv);
                float3 sky = prefiltered * environment_strength;
                float3 local = max(0.0, radiance - weights.z * sky);
                // A visible local capture already contains occlusion. Preserve
                // more of its directional contrast than the unobstructed sky's.
                // At high roughness the blocked portion can reflect nearby geometry.
                // Its broad incident radiance is approximated by the receiver's E/pi.
                float3 broad = min(sky, surface.sky_visibility * surface.baked_incident)
                    + (1.0 - surface.sky_visibility) * surface.baked_incident;
                radiance = weights.z * lerp(sky, broad, mix)
                    + lerp(local, min(local, (1.0 - weights.z) * surface.baked_incident), 0.5 * mix);
            }
            if (weights.z < 1.0 || surface.lightmapped_reflection) {
                indirect = indirect_diffuse * (camera.shadow_bias.w >= 1.0 ? 1.0 : environment_strength)
                    + radiance * split_sum;
            }
        }
#ifdef POST_SURFACE
        post_diffuse=indirect_diffuse*(camera.shadow_bias.w>=1.?1.:environment_strength);
        post_specular=max(0.,indirect-post_diffuse);
        post_response=saturate(dot(split_sum,float3(0.2126,0.7152,0.0722)));
#endif
    }
#ifdef SASHIKO_CHARACTER_LIGHTING
    // The character pass integrates direct light over the skin or cornea.
    return indirect;
#else
#ifdef SASHIKO_GRAPH_LIGHTING
    float3 direct = graph_direct(v,l) * camera.light_color.rgb;
    // A coat can see the light even when the substrate is facing away.
    nl = any(direct > 0.) ? 1. : 0.;
#else
    float3 direct = direct_brdf * camera.light_color.rgb * nl;
#endif
    float3 receiver = surface.geometric_normal;
    float through = 0.0;
    [branch]
    if (surface.leaf_cluster) {
        // A thin cluster can receive light on either side of the sheet.
        // Use its triangle, not its canopy normal, for receiver bias.
        receiver = dot(receiver, l) < 0.0 ? -receiver : receiver;
        float back = saturate(-dot(v, l));
        float wrap = saturate(-dot(n, l));
#ifdef SASHIKO_LEAF_CARDS
        if (surface.needle.w > 0.) {
            through = needle_through;
            direct += diffuse_color * camera.light_color.rgb * (through / PI);
        } else if (blade) {
            float aligned = back * back;
            // A broad transmitted lobe follows the back face. A smaller
            // forward lobe follows the sun, including on an edge-on ribbon.
            // Unresolved silk gathers light from many fibre orientations.
            float projected = plume ? .18 + .65 * wrap : saturate((.12 - dot(n, l)) / 1.12);
            float phase = plume ? .26 + 1.68 * aligned * aligned : .78 + .68 * aligned * aligned;
            through = surface.transmission * projected * phase;
            // Forward scattering from pale fibres retains more of the
            // illuminant's colour than light passing through a green blade.
            float3 tint = plume ? lerp(surface.base_color, 1., .34 * aligned * surface.transmission)
                                : surface.base_color;
            direct += tint * camera.light_color.rgb * (through / PI);
            // VSM resolves the local shadow near the camera. Account for
            // the missing fine foliage and fade in the full estimate as
            // the individual shadow proxies leave the neighbourhood.
            float unresolved = smoothstep(3.75, 10., length(camera.eye.xyz - position));
            float loss = lerp(.055, .78, unresolved) * surface.overhead;
            direct *= 1. - loss;
        } else
#endif
        {
            through = surface.transmission * wrap * (0.18 + 0.62 * back * back);
            direct += diffuse_color * camera.light_color.rgb * (through / PI);
        }
    }
#ifdef SASHIKO_LEAF_CARDS
    // This component is zero where the full shadow is resolved. A
    // distant cluster still receives light through neighbouring gaps.
    if (surface.woodland != 0u)
        direct *= 1. - .89 * surface.overhead * (1. - distant_weight(length(position - camera.eye.xyz)));
#endif
    // Reflected and transmitted sunlight share one visibility query.
    float shadow_visibility = 1.0;
#ifndef SASHIKO_DIAG_NO_SHADOW
    if (nl != 0.0 || through != 0.0) { shadow_visibility = sun_visibility(position, receiver, l); }
#endif
    return direct * shadow_visibility + indirect + surface.emissive;
#endif
}
