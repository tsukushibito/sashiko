Texture2D<float4> reflection_probes : register(t4, space2);

cbuffer ReflectionMetadata : register(b5, space2) {
    float3 grid_origin;
    uint probe_count;
    float3 grid_scale;
    uint scenario_count;
    uint4 candidate_masks[16];
    float4 probe_records[96];
};

float3 probe_level(float2 uv, uint level, uint first_row, float atlas_height) {
    uint rows = 64u >> level;
    float v = float(first_row + (level == 6u ? 128u : 128u - 2u * rows))
        + clamp(uv.y * rows, 0.5, rows - 0.5);
    return reflection_probes.SampleLevel(environment_sampler, float2(uv.x, v / atlas_height), 0).rgb;
}

float3 probe_specular(uint row, float3 ray, float roughness, float blend, float height, bool single) {
    float2 uv = float2(dot(ray.xz, ray.xz) > 1e-20 ? 0.5 + atan2(ray.z, ray.x) / (2.0 * PI) : 0.5,
                       acos(clamp(ray.y, -1.0, 1.0)) / PI);
    float lod = saturate(roughness) * 6.0;
    uint a = uint(lod);
    uint b = min(a+1u,6u);
    if (!single && blend == 1.0) row += 132u;
    float3 day = lerp(probe_level(uv,a,row,height), probe_level(uv,b,row,height), frac(lod));
    [branch] if (single || blend == 0.0 || blend == 1.0) return day;
    float3 dusk = lerp(probe_level(uv,a,row+132u,height), probe_level(uv,b,row+132u,height), frac(lod));
    return lerp(day,dusk,blend);
}

// Streamed atlases carry spatial metadata in the first two RGBA32F rows.
// Level zero alpha is distance to the first static surface seen by the capture.
float4 stream_record(uint index) {
    return reflection_probes.Load(int3(index % 128u, index / 128u, 0));
}

float capture_visibility(float3 offset, float3 plane, uint row) {
    float d = length(offset);
    if (d < 0.001) return 1.0;
    // The plane faces the camera. A capture behind this receiver belongs to
    // the other side, even when its first hit is the receiver itself.
    float plane_offset = dot(plane, offset);
    if (plane_offset > 0.0) return 0.0;
    float3 dir = offset / d;
    float longitude = dot(dir.xz, dir.xz) > 1e-20 ? atan2(dir.z, dir.x) : 0.0;
    float2 uv = float2(0.5 + longitude / (2.0 * PI), acos(clamp(dir.y, -1.0, 1.0)) / PI);
    float2 texel = uv * float2(128, 64) - 0.5;
    int2 base = (int2)floor(texel);
    float2 f = frac(texel);
    // Both longitude and latitude advance by pi/64 per texel. Form the
    // adjacent ray by rotating the first tap, including wrap and pole clamps.
    const float cos_step = 0.9987954562;
    const float sin_step = 0.0490676743;
    float lon = ((base.x + 0.5) / 128.0 - 0.5) * (2.0 * PI);
    float lat = (clamp(base.y, 0, 63) + 0.5) * PI / 64.0;
    float2 first_lon = float2(cos(lon), sin(lon));
    float2 first_lat = float2(cos(lat), sin(lat));
    float2 next_lon = cos_step * first_lon + sin_step * float2(-first_lon.y, first_lon.x);
    float2 next_lat = base.y < 0 || base.y >= 63 ? first_lat
        : cos_step * first_lat + sin_step * float2(-first_lat.y, first_lat.x);
    float visibility = 0.0;
    [unroll] for (int y = 0; y < 2; ++y) {
        float2 elevation = y == 0 ? first_lat : next_lat;
        [unroll] for (int x = 0; x < 2; ++x) {
            int2 t = int2((base.x + x + 128) % 128, clamp(base.y + y, 0, 63));
            float depth = reflection_probes.Load(int3(t.x, (int)row + t.y, 0)).a;
            float2 azimuth = x == 0 ? first_lon : next_lon;
            float3 tap = float3(azimuth.x * elevation.y, elevation.x, azimuth.y * elevation.y);
            // Compare on the receiver plane so an oblique surface need not shadow itself.
            float denom = dot(plane, tap);
            float target = denom < -0.0001 ? clamp(plane_offset / denom, 0.8*d, 1.2*d) : d;
            // A small normal displacement on a folded surface translates
            // into a larger radial depth error at grazing incidence.
            float bias = max(0.015, 0.002*d) / max(abs(denom), 0.2);
            float weight = (x == 0 ? 1.0-f.x : f.x) * (y == 0 ? 1.0-f.y : f.y);
            visibility += weight * step(target - bias, depth);
        }
    }
    return visibility;
}

float3 local_specular(float3 world, float3 plane, float3 reflected, float roughness, float3 global, float parameter,
                      out float3 weights) {
    uint width, height;
    reflection_probes.GetDimensions(width, height);
    float3 radiance = 0.0;
    float total = 0.0;
    weights = 0.0;
    float blend = saturate(parameter - floor(parameter * 0.5) * 2.0);
    // The bound also applies to arbitrary textures supplied to the safe graph API.
    bool streamed = width == 128u && height % 132u == 2u;
    uint4 header = 0u;
    if (streamed) header = (uint4)stream_record(0);
    bool single = streamed || scenario_count == 1u;
    uint rows = single ? 132u : 264u;
    uint count = width == 128u ? min(min(height / rows, probe_count), 32u) : 0u;
    if (streamed) count = min(min(header.x,(height-2u)/132u),32u);
    uint candidates = count == 32u ? 0xffffffffu : (1u << count) - 1u;
    float3 scale = streamed ? stream_record(2).xyz : grid_scale;
    float3 origin = streamed ? stream_record(1).xyz : grid_origin;
    if (count > 4u && scale.x > 0.0) {
        float3 coord = (world-origin)*scale;
        // Raw graph callers may supply arbitrary FP32 data in either buffer.
        if (all(isfinite(coord))) {
            uint3 cell = (uint3)clamp(coord, 0.0, 3.0);
            uint index = cell.x+4u*cell.y+16u*cell.z;
            if (streamed) {
                uint2 halves = (uint2)stream_record(3u + index).xy;
                candidates &= halves.x | (halves.y << 16u);
            } else candidates &= candidate_masks[index >> 2u][index & 3u];
        }
    }
    uint4 chosen = 0u;
    float4 best = 0.0;
    uint chosen_count = 0u;
    if (streamed) {
        uint limit = clamp(header.y,1u,4u);
        while (candidates != 0u) {
            uint i = firstbitlow(candidates);
            candidates &= candidates - 1u;
            float4 c = stream_record(67u+3u*i);
            float3 inside = min(world-stream_record(68u+3u*i).xyz,stream_record(69u+3u*i).xyz-world);
            float w = saturate(min(inside.x,min(inside.y,inside.z))/c.w);
            if (!(w > best[limit - 1u])) continue;
            w *= capture_visibility(world-c.xyz,plane,2u+132u*i);
            if (w <= 0.0) continue;
            [unroll] for (uint k=0u;k<4u;++k) {
                if (k<limit && w>best[k]) {
                    float displaced_weight = best[k];
                    best[k] = w;
                    w = displaced_weight;
                    uint displaced_slot = chosen[k];
                    chosen[k] = i;
                    i = displaced_slot;
                }
            }
            chosen_count=min(chosen_count+1u,limit);
        }
        candidates = (1u << chosen_count)-1u;
    }
    while (candidates != 0u) {
        uint i = firstbitlow(candidates);
        candidates &= candidates-1u;
        uint slot = i;
        if (streamed) i = chosen[slot];
        uint row = i*rows + (streamed ? 2u : 0u);
        float4 capture = streamed ? stream_record(67u+3u*i) : probe_records[3u*i];
        float3 lo = streamed ? stream_record(68u+3u*i).xyz : probe_records[3u*i+1u].xyz;
        float3 hi = streamed ? stream_record(69u+3u*i).xyz : probe_records[3u*i+2u].xyz;
        float3 inside = min(world-lo,hi-world);
        float distance = min(inside.x,min(inside.y,inside.z));
        if (!(distance > 0.0 && capture.w > 0.0)) continue;
        float w = streamed ? best[slot] : saturate(distance / capture.w);
        // Intersect the outgoing ray with the nearest positive box face.
        float3 extent = lerp(world-lo, hi-world, step(0.0,reflected));
        float3 t = extent / max(abs(reflected),1e-20);
        float far_t = min(t.x,min(t.y,t.z));
        float3 ray = unit_or(world-capture.xyz+far_t*reflected,reflected);
        radiance += w * probe_specular(row, ray, roughness, blend, float(height), single);
        total += w;
        weights[i%2u] += w;
    }
    float divisor = max(1.0,total);
    weights.xy /= divisor;
    weights.z = saturate(1.0-total);
    return radiance / divisor + weights.z*global;
}
