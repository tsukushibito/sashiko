// The preintegrated map contains two independent slabs, padded by sampling
// from texel centres so that repeat samplers never bleed across their edges.
float3 diffusion_response(float x, float y, uint region) {
    float2 size = max(texture_size(profile_map) * float2(1, .5), 1.0);
    float2 uv = (0.5 + saturate(float2(x,y)) * (size - 1.0)) / size;
    uv.y = (region + uv.y) * .5;
    return profile_map.SampleLevel(profile_sampler, uv, 0.0).rgb;
}

// Approximate the first two depth moments directly from the shared CSM.
// Relative depths in metres avoid cancellation for a face close to the camera.
// The footprint is held constant across projection and cascade changes.
float skin_moments(uint cascade, float3 world, float sigma) {
    cascade = min(cascade, 3u);
    float4 clip = mul(float4(world, 1), camera.shadow_view_projection[cascade]);
    if (!(clip.w > 1e-20)) return 1.0;
    float3 p = clip.xyz / clip.w;
    float2 uv = p.xy * .5 + .5;
    if (any(uv < 0.0) || any(uv > 1.0) || p.z < 0.0 || p.z > 1.0) return 1.0;
    uint2 extent;
    shadow_image0.GetDimensions(extent.x, extent.y);
    float texel = max(camera.shadow_texel_world[cascade], 1e-7);
    float2 step_uv = max(1.0, sigma / texel) / float2(extent);
    float inverse_scale = 1.0 / max(camera.shadow_depth_scale[cascade], 1e-7);
    float2 moments = 0.0;
    for (int y=-2; y<=2; ++y) {
        float wy = y==0 ? 6.0 : (abs(y)==1 ? 4.0 : 1.0);
        for (int x=-2; x<=2; ++x) {
            float wx = x==0 ? 6.0 : (abs(x)==1 ? 4.0 : 1.0);
            float2 tap = uv + float2(x, y) * step_uv;
            float z = any(tap < 0.0) || any(tap > 1.0) ? 1.0 : shadow_depth(cascade,tap);
            float dz = (p.z - z) * inverse_scale;
            moments += float2(dz, dz*dz) * (wx * wy / 256.0);
        }
    }
    float variance = max(moments.y - moments.x * moments.x, texel*texel*.1);
    float blocker = max(0.0, moments.x - texel * camera.shadow_bias.x);
    return variance / (variance + blocker * blocker);
}

float character_shadow(float3 world, float sigma) {
    float depth = dot(world - camera.eye.xyz, camera.camera_forward_blend.xyz);
    if (camera.environment.w <= 0.0 || depth < camera.eye.w || depth > camera.shadow_splits.w) return 1.0;
    uint cascade = depth <= camera.shadow_splits.x ? 0u :
        (depth <= camera.shadow_splits.y ? 1u : (depth <= camera.shadow_splits.z ? 2u : 3u));
    float visibility = skin_moments(cascade, world, sigma);
    float start = cascade == 0u ? camera.eye.w : camera.shadow_splits[max(cascade,1u)-1u];
    float end = camera.shadow_splits[cascade];
    float span = max((end - start) * saturate(camera.camera_forward_blend.w), 1e-6);
    float blend = saturate((depth - end + span) / span);
    if (blend > 0.0) {
        float next = cascade < 3u ? skin_moments(cascade+1u, world, sigma) : 1.0;
        visibility = lerp(visibility, next, blend);
    }
    return visibility;
}

float transmission(float3 world, float3 n, float3 light, float radius) {
    float back = saturate(0.3 - dot(n, light));
    float depth = dot(world - camera.eye.xyz, camera.camera_forward_blend.xyz);
    if (back <= 0.0 || camera.environment.w <= 0.0 || depth < camera.eye.w ||
        depth > camera.shadow_splits.w) return 0.0;
    uint cascade = depth <= camera.shadow_splits.x ? 0u :
        (depth <= camera.shadow_splits.y ? 1u : (depth <= camera.shadow_splits.z ? 2u : 3u));
    float4 clip = mul(float4(world,1), camera.shadow_view_projection[cascade]);
    if (!(clip.w > 1e-20)) return 0.0;
    float3 p = clip.xyz / clip.w;
    float2 uv = p.xy * 0.5 + 0.5;
    if (any(uv < 0.0) || any(uv > 1.0) || p.z < 0.0 || p.z > 1.0) return 0.0;
    float texel = max(camera.shadow_texel_world[cascade], 1e-7);
    uint2 extent;
    shadow_image0.GetDimensions(extent.x, extent.y);
    float2 step_uv = max(1.0, radius * .35 / texel) / float2(extent);
    float inverse_scale = 1.0 / max(camera.shadow_depth_scale[cascade], 1e-7);
    float scatter = 0.0;
    // Positive distances to the light-facing surface only. Cleared texels and
    // gaps cannot inject light. The falloff rejects unrelated distant blockers.
    for (int i = 0; i < 5; ++i) {
        float2 axis = i == 0 ? float2(0,0) : i == 1 ? float2(1,0) :
            i == 2 ? float2(-1,0) : i == 3 ? float2(0,1) : float2(0,-1);
        float2 tap = uv + step_uv * axis;
        if (any(tap < 0.0) || any(tap > 1.0)) continue;
        float thickness = (p.z - shadow_depth(cascade,tap)) * inverse_scale;
        float d = thickness / max(radius, 1e-6);
        scatter += thickness > .25 * texel ? exp(-.5 * d * d) : 0.0;
    }
    return back * scatter * .2;
}

Response skin_response(CharacterVertex input, SurfaceFrame f, float3 base, float4 detail, float shadow) {
    float radius = face.optical.x;
    float scale = input.scale_pupil.x;
    float texel_density = texture_size(detail_map).x / max(1e-5, face.base.w * scale);
    float level = log2(max(1.0, radius * texel_density));
    float3 low = detail_map.SampleLevel(detail_sampler, input.uv, level).xyz;
    float3 fine_n = detail_normal(f, detail.xyz, face.optical.w);
    float3 soft_n = detail_normal(f, low, face.optical.w);
    float4 deep = color_map.SampleGrad(color_sampler, input.uv, f.dx, f.dy);
    float mu = dot(f.n, f.light);
    float fine = dot(fine_n, f.light);
    float soft = dot(soft_n, f.light);
    float3 diffuse = saturate(fine) * shadow;
    if ((input.controls & 1u) != 0u) {
        // Long wavelengths see less high-frequency geometry. Add only the
        // curved-surface correction, so flat areas retain their local normals.
        float3 filtered = lerp(fine.xxx, soft.xxx, float3(.90,.62,.44));
        float3 edge = shadow;
        float3 correction = 0.0;
        if (has_map(4u)) {
            float curvature = has_map(2u) ? 500.0 * detail.a * detail.a / scale : 0.0;
            correction = diffusion_response(mu * .5 + .5, curvature * radius / 1.5, 0u) - saturate(mu);
            edge = diffusion_response(shadow, radius / .0027, 1u);
        }
        diffuse = max(0.0, saturate(filtered) + correction) * edge;
    }
    if ((input.controls & 2u) != 0u && has_map(8u)) {
        diffuse += deep.rgb * face.optical.z * transmission(input.world, soft_n, f.light, face.optical.y);
    }
    Response r;
    r.reflectance = has_map(8u) ? deep.a : face.highlight.w;
    r.base = base * face.base.rgb;
    r.normal = fine_n;
    r.roughness = face.highlight.x;
    r.occlusion = 1.0;
    float spec = highlight(fine_n, f, r.reflectance, r.roughness);
    if ((input.controls & 4u) != 0u) {
        spec = lerp(spec, highlight(fine_n, f, r.reflectance, face.highlight.y), face.highlight.z);
    }
    r.direct = r.base * diffuse / PI + spec * smoothstep(.35,.65,shadow);
    return r;
}
