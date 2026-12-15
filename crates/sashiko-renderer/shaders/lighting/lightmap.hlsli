#include "virtual_texture.hlsli"
// Page texels contain linear diffuse irradiance for consecutive lighting keys.
// Rectangles include a filtering gutter. The descriptor selects the page pair.
#ifdef COMPACT_LIGHTMAP
Texture2D<float4> surface_aux : register(t6, space2);

// Each RGBA8_UNORM texel stores one little-endian integer. Bound every load
// to its selected view, including addresses derived from the tile directory.
uint surface_word(uint index) {
    uint width, height;
    surface_aux.GetDimensions(width, height);
    index = min(index, width * height - 1u);
    uint4 rgba = uint4(round(saturate(surface_aux.Load(int3(index % width, index / width, 0))) * 255.0));
    return rgba.r | (rgba.g << 8u) | (rgba.b << 16u) | (rgba.a << 24u);
}
float4 surface_table(uint texel, uint2 dims) {
    uint i = 4u * texel;
    return float4(surface_word(i), surface_word(i + 1u), surface_word(i + 2u), surface_word(i + 3u));
}
uint surface_sky_mask(uint at, uint2 dims, uint header) {
    at = min(at, dims.x * dims.y - 1u);
    uint2 xy = uint2(at % dims.x, at / dims.x);
    uint tile = (xy.y >> 3u) * ((dims.x + 7u) >> 3u) + (xy.x >> 3u);
    uint descriptor = surface_word(4u * header + tile);
    uint bits = descriptor >> 28u;
    if (bits == 15u) return descriptor & 0xffffffu;
    uint body = descriptor & 0xfffffffu;
    uint local = (xy.y & 7u) * 8u + (xy.x & 7u);
    if (bits == 0u) {
        uint bit = 24u * local;
        uint first = body + bit / 32u;
        uint shift = bit % 32u;
        uint mask = surface_word(first) >> shift;
        if (shift > 8u) mask |= surface_word(first + 1u) << (32u - shift);
        return mask & 0xffffffu;
    }
    if (bits != 1u && bits != 2u && bits != 4u) return 0u;
    uint colors = 1u << bits;
    uint bit = bits * local;
    uint indices = surface_word(body + colors + bit / 32u);
    return surface_word(body + ((indices >> (bit % 32u)) & (colors - 1u))) & 0xffffffu;
}
#else
#define surface_table probe_load
#endif
float4 surface_texel(uint index, uint2 dims, uint keys, float phase, uint start) {
    uint at = start + index * keys + (uint)phase;
    float4 value = probe_load(at, dims);
    if (frac(phase) > 0.0)
        value.rgb = lerp(value.rgb, probe_load(at + 1u, dims).rgb, frac(phase));
#ifdef COMPACT_LIGHTMAP
    value.a = float(surface_sky_mask(at, dims, start));
#endif
    return value;
}
#ifdef INDIRECT_SHADOW
#if defined(SHADOW_HALF_RESOLVE) && BISTRO_LOCAL_LIGHTS == 2
#define shadow_table local_lights
#else
Texture2D<float4> shadow_table : register(t5, space0);
#endif
float4 shadow_texel(uint at, uint width) {
    return shadow_table.Load(int3(at % width, at / width, 0));
}
float indirect_visibility(float3 position, float3 normal, float2 pixel) {
    uint width, height;
    shadow_table.GetDimensions(width, height);
    uint texels = width * height;
    if (texels < 260u) return 1.0;
    uint2 tile = uint2(clamp(pixel * shadow_texel(0u, width).xy, 0.0, 15.0));
    float2 range = shadow_texel(1u + tile.y * 16u + tile.x, width).xy;
    uint first = min(uint(range.x), texels * 4u);
    uint count = min(uint(range.y), texels * 4u - first);
    float occlusion = 0;
    [loop] for (uint j = 0u; j < count; ++j) {
        uint word = first + j;
        uint i = min(uint(shadow_texel(word / 4u, width)[word % 4u]), texels - 3u);
        float4 a = shadow_texel(i, width);
        float3 segment = shadow_texel(i+1u, width).xyz - a.xyz;
        float4 lighting = shadow_texel(i+2u, width);
        float t = saturate(dot(position - a.xyz, segment) / max(dot(segment,segment), 1e-20));
        float3 delta = a.xyz + segment*t - position;
        float distance = length(delta);
        if (distance >= 6.0*a.w || dot(delta, normal) <= -a.w) continue;
        float3 axis = delta / max(distance, 1e-10);
        float ratio = saturate(a.w / max(distance, 1e-10));
        float angle = asin(ratio);
        float separation = acos(clamp(dot(axis,lighting.xyz), -1.0, 1.0));
        const float cone = 0.65;
        float overlap = smoothstep(0.0, 1.0, (angle + cone - separation) / (2.0*min(angle,cone)));
        float directional = overlap * saturate(angle*angle / (cone*cone));
        float contact = ratio*ratio*saturate(dot(axis,normal));
        float fade = 1.0 - smoothstep(4.0, 6.0, distance/a.w);
        occlusion = max(occlusion, fade * lerp(contact, directional, lighting.w));
    }
    return 1.0 - occlusion;
}
#if defined(SHADOW_HALF_RESOLVE) || defined(SHADOW_RECEIVER)
#include "octahedral.hlsli"
#endif
#ifdef SHADOW_RECEIVER
float4 half_receiver(float3 position, float3 normal, float3 pixel) {
    float2 full_extent = shadow_texel(0u, 1u).zw;
    float2 full_pixel = pixel.xy * full_extent / ceil(full_extent * 0.5);
    // Integers through 1024 are exact in RGBA16F. Splitting before the
    // attachment conversion also tolerates round-toward-zero stores.
    float scaled_depth = pixel.z * 1024.0;
    return float4(indirect_visibility(position, normal, full_pixel), floor(scaled_depth),
        frac(scaled_depth), pack_geometric_normal(normal));
}
#endif
#ifdef SHADOW_HALF_RESOLVE
Texture2D<float4> half_shadow : register(t6, space0);
float resolve_visibility(float3 position, float3 normal, float3 pixel, float2 slope) {
    uint w,h;
    half_shadow.GetDimensions(w,h);
    float2 scale = float2(w,h) / shadow_texel(0u, 1u).zw;
    float2 coord = pixel.xy * scale - 0.5;
    uint tw, th;
    shadow_table.GetDimensions(tw, th);
    uint2 tile = uint2(clamp(pixel.xy * shadow_texel(0u, tw).xy, 0.0, 15.0));
    if (1u + tile.y * 16u + tile.x >= tw * th ||
        shadow_texel(1u + tile.y * 16u + tile.x, tw).y == 0.0) return 1.0;
    float total = 0, visibility = 0, lowest = 1, highest = 0;
    [unroll] for (int y = 0; y < 2; ++y) {
        [unroll] for (int x = 0; x < 2; ++x) {
            int2 texel = clamp(int2(floor(coord)) + int2(x,y), int2(0,0), int2(w-1,h-1));
            float4 sample = half_shadow.Load(int3(texel,0));
            float z = (sample.y + sample.z) / 1024.0;
            float projected = pixel.z + dot((float2(texel)+0.5)/scale-pixel.xy, slope);
            if (sample.w == 0.0 || abs(z-projected)>1e-6 || dot(normal,unpack_geometric_normal(sample.w))<0.98) continue;
            float2 weights = lerp(1.0-frac(coord), frac(coord), float2(x,y));
            float weight = weights.x * weights.y;
            visibility += sample.x * weight;
            total += weight;
            lowest = min(lowest, sample.x);
            highest = max(highest, sample.x);
        }
    }
    if (total > 0.0 && highest - lowest < 0.1) return visibility / total;
    return indirect_visibility(position, normal, pixel.xy);
}
#endif
#endif
// Each bit is a visibility ray through a quadrant of a world-space cube face.
// Evaluate before spatial interpolation. Integer masks cannot be interpolated.
float filtered_sky_visibility(uint4 masks, float2 t, float3 reflected, float3 normal, float roughness) {
    if (all(masks == 0u)) return 0.0;
    float4 visible = 0.0;
    float total = 0.0;
    float exponent = lerp(32.0, 1.0, roughness * roughness);
    float3 axis = unit_or(lerp(reflected,normal,roughness*roughness),normal);
    [loop] for (uint bit = 0u; bit < 24u; ++bit) {
        float3 d = float3((bit & 4u) == 0u ? 1.0 : -1.0,
            (bit & 2u) == 0u ? 0.5 : -0.5, (bit & 1u) == 0u ? 0.5 : -0.5) * 0.81649658;
        d = bit < 8u ? d : (bit < 16u ? d.zxy : d.yzx);
        float w = dot(normal,d) > 0.0 ? pow(saturate(dot(axis,d)), exponent) : 0.0;
        visible += float4((masks >> bit) & 1u) * w;
        total += w;
    }
    float4 weights = float4((1-t.x)*(1-t.y),t.x*(1-t.y),(1-t.x)*t.y,t.x*t.y);
    return saturate(dot(visible,weights) / max(total,1e-20));
}
void apply_lightmap(inout Surface s, uint slot, bool front, float2 uv, float4 grad, float3 position
#ifdef INDIRECT_SHADOW
    , float3 pixel
#ifdef SHADOW_HALF_RESOLVE
    , float2 depth_slope
#endif
#endif
) {
    s.lightmapped_reflection = false;
    s.sky_visibility = 1.0;
    if (baked_debug() > 0u) { s.occlusion = 1.0; s.emissive = 0.0; }
    if (slot == 0u || camera.shadow_bias.w == 0.0 || camera.shadow_bias.w >= 16.0) return;
    uint2 dims;
    irradiance_image.GetDimensions(dims.x, dims.y);
    float4 header, p00, p10, p01, p11;
    float2 t;
#ifndef COMPACT_LIGHTMAP
    // The high bit is disjoint from authored slots (at most 23 bits).
    // Filter the four masks individually, including on the two sides of a tile.
    if ((slot & 0x80000000u) != 0u) {
        header = float4(0.0, 0.0, 0.0, float((slot >> 28u) & 3u));
        uint directory = slot & 0x0fffffffu;
        float2 xy = vt_position(irradiance_image, dims, 6u, directory, uv, grad.xy, grad.zw) - 0.5;
        uint2 at = min(uint2(max(xy, 0.0)), dims - 1u);
        uint2 next = min(at + 1u, dims - 1u);
        p00 = irradiance_image.Load(int3(at, 0));
        p10 = irradiance_image.Load(int3(next.x, at.y, 0));
        p01 = irradiance_image.Load(int3(at.x, next.y, 0));
        p11 = irradiance_image.Load(int3(next, 0));
        t = frac(xy);
    } else
#endif
    {
        uint last = dims.x * dims.y - 1u;
        header = surface_table(0u, dims);
        if (slot > probe_index(header.x, last / 2u)) return;
        uint keys = clamp(probe_index(header.y, 16u), 1u, 16u);
        uint start = probe_index(header.z, last);
        float4 rect = surface_table(2u * slot - 1u, dims);
        uint origin = probe_index(front ? rect.x : rect.z, last);
        uint pitch = probe_index(front ? rect.y : rect.w, 2048u);
        float2 extent = clamp(surface_table(2u * slot, dims).xy, 1.0, 2048.0);
        float2 coord = saturate(uv) * extent - 0.5;
        int2 xy = (int2)floor(coord);
        uint i = uint(int(origin) + xy.x + xy.y * int(pitch));
        // A negative scenario word selects surface pages with ordinary environment diffuse.
        float blend = camera.shadow_bias.w < 0.0 ? saturate(-1.0 - camera.shadow_bias.w) : baked_blend();
        float phase = blend * (keys - 1u);
        p00 = surface_texel(i,dims,keys,phase,start);
        p10 = surface_texel(i+1u,dims,keys,phase,start);
        p01 = surface_texel(i+pitch,dims,keys,phase,start);
        p11 = surface_texel(i+pitch+1u,dims,keys,phase,start);
        t = frac(coord);
    }
    float3 irradiance = lerp(lerp(p00.rgb,p10.rgb,t.x),lerp(p01.rgb,p11.rgb,t.x),t.y);
#ifdef COMPACT_LIGHTMAP
    uint flags = uint(header.w);
    irradiance *= asfloat((127u + (flags >> 2u)) << 23u);
    header.w = float(flags & 3u);
#endif
    if (header.w == 2.0 || header.w == 3.0) {
        uint4 masks = uint4(clamp(float4(p00.a,p10.a,p01.a,p11.a),0.0,16777215.0));
        float3 view = camera.light_color.w > 0.0 ? -camera.camera_forward_blend.xyz : camera.eye.xyz-position;
        float3 reflected = reflect(-unit_or(view,s.normal),s.normal);
        s.sky_visibility = filtered_sky_visibility(masks,t,reflected,s.geometric_normal,s.roughness);
    }
#ifdef INDIRECT_SHADOW
#ifdef SHADOW_HALF_RESOLVE
    irradiance *= resolve_visibility(position, s.geometric_normal, pixel, depth_slope);
#else
    irradiance *= indirect_visibility(position, s.geometric_normal, pixel.xy);
#endif
#endif
    // With no material emission or AO to preserve, the existing HDR RGB
    // channels can carry the uncolored incident light through the G-buffer.
#ifdef MATERIAL_ALLOWS_LIGHTMAPPED_REFLECTION
    s.lightmapped_reflection = MATERIAL_ALLOWS_LIGHTMAPPED_REFLECTION &&
        (header.w == 1.0 || header.w == 3.0) && baked_debug() == 0u && abs(camera.environment.w) >= 2.0 && s.roughness > 0.25;
#endif
    if (s.lightmapped_reflection)
        s.emissive = irradiance / PI;
    else if (baked_debug() == 0u)
        s.emissive += irradiance * s.base_color * (1.0 - s.metallic) * s.occlusion / PI;
    else
        s.emissive = baked_debug() == 1u ? irradiance / PI : float3(0.9, 0.3, 0.04);
    s.occlusion = 0.0;
}
