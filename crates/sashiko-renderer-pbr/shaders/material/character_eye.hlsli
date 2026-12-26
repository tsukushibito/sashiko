// The cornea contributes the specular interface. The iris is recessed within
// this same opaque draw, keeping camera depth and shadow coverage unambiguous.
float2 iris_offset(SurfaceFrame f, float3 view, float ior) {
    float3 ray = refract(-view, f.n, 1.0 / ior);
    return float2(dot(ray, f.t), -dot(ray, f.b)) / max(-dot(ray, f.n), .25);
}

Response eye_response(CharacterVertex input, SurfaceFrame f, float3 sclera, float4 detail, float shadow) {
    float2 uv = input.uv - .5;
    float ior = max(face.highlight.x, 1.0);
    float radius = max(face.optical.y, .001);
    if ((input.controls & 8u) != 0u) {
        // The authored UVs already include the frontal projection. Only
        // apply displacement relative to that ray, even after the eye turns.
        float3 axis = unit_or(input.axis, f.n);
        float2 shift = iris_offset(f, f.view, ior) - iris_offset(f, axis, ior);
        float limit = 1.0 - smoothstep(radius, radius * 1.4, length(uv));
        uv += shift * (face.optical.z / max(.0001, face.optical.w)) * limit;
    }

    float distance = length(uv);
    float radial = saturate(distance / radius);
    float power = clamp(1.0 - input.scale_pupil.y, .1, 1.0);
    float src = (1.0 - pow(1.0 - radial, power)) * face.optical.x;
    float2 iris_uv = .5 + uv * (src / max(distance, .00001));
    float scale = face.optical.x / radius;
    float3 iris = color_map.SampleGrad(color_sampler, iris_uv, f.dx * scale, f.dy * scale).rgb;
    float coverage = has_map(8u) ? smoothstep(0.0, 1.0/30.0, radius - distance) : 0.0;
    iris *= 1.0 - face.highlight.w * smoothstep(.75, .96, radial);

    float3 veins = detail_normal(f, detail.xyz, .05);
    float3 n = unit_or(lerp(veins, f.n, coverage), f.n);
    float roughness = lerp(face.highlight.z, face.highlight.y, coverage);
    float dielectric = (ior-1.0)/(ior+1.0);
    float f0 = dielectric * dielectric;
    float3 diffuse = saturate(dot(lerp(n, f.n, .8), f.light));
    if ((input.controls & 1u) != 0u) {
        float3 wrap = float3(.14,.07,.045) * (1.0 - coverage);
        diffuse = saturate((dot(f.n, f.light) + wrap) / (1.0 + wrap));
    }
    Response r;
    r.occlusion = 1.0;
    if ((input.controls & 16u) != 0u && has_map(4u)) {
        float4 q = input.eye_rotation;
        float3 p = input.local - face.base.xyz;
        float3 head = p + 2.0 * cross(q.xyz, cross(q.xyz, p) + q.w * p);
        float2 socket = .5 + head.xy * float2(1,-1) / max(face.base.w,.00001);
        float free = profile_map.SampleLevel(profile_sampler, clamp(socket, .005, .995), 0).r;
        r.occlusion = lerp(.58,1.0,smoothstep(0.0,.83,free));
    }
    r.normal = n;
    r.base = lerp(sclera, iris, coverage);
    r.roughness = roughness;
    r.reflectance = f0;
    r.direct = shadow * (r.occlusion * r.base * diffuse / PI + highlight(n, f, f0, roughness));
    return r;
}
