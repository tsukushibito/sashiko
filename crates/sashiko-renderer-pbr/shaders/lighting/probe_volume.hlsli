uint baked_debug() {
    if (camera.shadow_bias.w >= 16.0) return 0u;
    return (uint)clamp(floor((camera.shadow_bias.w - 1.0) * 0.5), 0.0, 3.0);
}
float baked_blend() {
    return saturate(camera.shadow_bias.w - 1.0 - 2.0 * (float)baked_debug());
}
// RGB irradiance SH in world space. Bound every texture fetch and
// traversal even for graph users supplying an unrelated image or uniform.
float4 probe_load(uint index, uint2 dims) {
    index = min(index, dims.x * dims.y - 1u);
    return irradiance_image.Load(int3(index % dims.x, index / dims.x, 0));
}
// The DDGI publication image stores bordered octahedral irradiance and distance tiles.
// Header float components are four exact bytes each so translation and small
// spacing do not lose precision at large world coordinates.
// Both 16-texel headers fit in the first row after the DDGI width check.
float ddgi_header(uint i) {
    uint4 b = (uint4)clamp(irradiance_image.Load(int3(i,0,0)),0,255);
    return asfloat(b.x | b.y << 8 | b.z << 16 | b.w << 24);
}
float2 ddgi_uv(float3 n, float floorLength = 1e-10) {
    n /= max(dot(abs(n),float3(1,1,1)),floorLength);
    float2 uv = n.z < 0 ? (1-abs(n.yx))*float2(n.x<0 ? -1:1,n.y<0 ? -1:1) : n.xy;
    return uv*0.5+0.5;
}
// Row starts for irradiance, visibility and (if present) directional radiance.
// All three have a folded texel border, including at the poles.
uint3 ddgi_rows(uint count, uint headers) {
    uint light = (headers + count + 2047u) / 2048u;
    uint depth = light + 8u * ((count + 255u) / 256u);
    return uint3(light, depth, depth + 16u * ((count + 127u) / 128u));
}
#ifdef FROXEL_INDIRECT
// Averaging E(n)/pi over the sphere gives the mean incident radiance.
// Sample the six axes on the folded octahedron. Decode *before* averaging:
// a texel stores (E/(2*pi))^(1/5). Return sqrt(E/(2*pi)) for the gather.
float3 ddgi_air(uint2 tile, float2 invDims, SamplerState linearSampler) {
    const float2 axes[6] = {
        float2(1,4), float2(7,4), float2(4,1), float2(4,7), float2(4,4), float2(1,1)
    };
    float3 sum = 0;
    [unroll] for (uint i=0u; i<6u; ++i) {
        float3 v = max(irradiance_image.SampleLevel(linearSampler,(tile+axes[i])*invDims,0).rgb,0.);
        float3 v2 = v*v;
        sum += v2*v2*v;
    }
    return sqrt(sum/6.);
}
#endif
float4 ddgi_level(float3 p, float3 n, float3 geometric, uint2 dims,uint header,uint3 counts,
                  SamplerState linearSampler, float2 tileUV, uint3 rows, uint metadata, uint firstProbe,
                  out float edge, out float4 radiance) {
    edge=0;
    radiance=0;
    float3 origin = float3(ddgi_header(header+1u),ddgi_header(header+2u),ddgi_header(header+3u));
    float3 step_m = float3(ddgi_header(header+4u),ddgi_header(header+5u),ddgi_header(header+6u));
    float bias = ddgi_header(header+7u), limit = ddgi_header(header+8u);
    float3 local = p - origin;
    float3 tolerance = max(step_m*1e-5,abs(origin)*2.4e-7);
    if (any(local < -bias-tolerance) || any(local > step_m*(counts-1u)+bias+tolerance))
        return 0;
    float3 boundary=min(local+bias,step_m*(counts-1u)+bias-local)/max(step_m,1e-20);
    edge=saturate(min(boundary.x,min(boundary.y,boundary.z)));
#ifdef FROXEL_INDIRECT
    // Air has no receiver surface. Do not move the visibility ray toward the eye.
    float3 biased = local;
#else
    float3 view = camera.light_color.w > 0 ? -camera.camera_forward_blend.xyz : camera.eye.xyz-p;
    float3 biased = local + (geometric + view/max(length(view),1e-8))*bias;
#endif
    float3 cell = clamp(biased / max(step_m,1e-20),0,float3(counts-1u));
    uint3 base = min((uint3)cell,counts-2u);
    float3 f = cell - base;
    float2 lightUV = 1.0 + 6.0*ddgi_uv(n);
    float2 invDims = 1.0 / float2(dims);
    float3 sum = 0;
    float norm = 0;
    [loop] for(uint i=0;i<8u;++i) {
        uint3 offset = uint3(i&1u,(i>>1u)&1u,i>>2u), ijk=base+offset;
        uint probe = ijk.x+counts.x*(ijk.y+counts.y*ijk.z);
        uint id = firstProbe + probe;
        float4 data = probe_load(metadata+id,dims);
        if(data.w<=0.) continue;
        float3 probeLocal = (float3(ijk)+data.xyz)*step_m;
        float3 delta = biased-probeLocal;
        float dist=length(delta);
        uint2 lightTile = uint2(id%256u,id/256u)*8u + uint2(0u,rows.x);
        uint2 depthTile = uint2(id%128u,id/128u)*16u + uint2(0u,rows.y);
        // The L2 normalization cancels in the octahedral projection.
        // Since L1 >= L2, only the product of the two floors is needed.
        float2 depthUV = 1.0 + 14.0*ddgi_uv(delta,1e-17);
        float2 m = irradiance_image.SampleLevel(linearSampler,(depthTile+depthUV)*invDims,0).xy;
#ifndef FROXEL_INDIRECT
        float3 light = irradiance_image.SampleLevel(linearSampler,(lightTile+lightUV)*invDims,0).rgb;
#endif
        m*=2*float2(limit,limit*limit);
        float variance=abs(m.y-m.x*m.x), beyond=max(0,dist-m.x);
        float ratio = beyond==0 ? 1 : variance/(variance+beyond*beyond);
        float visibility=ratio*ratio*ratio;
        float3 trilinear=max(0.001,lerp(1-f,f,float3(offset)));
        float3 toProbe=probeLocal-local;
        float wrap=0.5+0.5*dot(toProbe,n)*rsqrt(max(dot(toProbe,toProbe),1e-16));
        float w=max(1e-6,(wrap*wrap+0.2)*max(0.05,visibility));
        // Suppress small weights cubically below 0.2.
        w *= min(1.0, w*w*25.0);
        w*=trilinear.x*trilinear.y*trilinear.z;
#ifdef FROXEL_INDIRECT
        sum+=w*ddgi_air(lightTile,invDims,linearSampler);
#else
        light=max(light,0);
        sum+=w*light*light*sqrt(light);
        [branch] if (rows.z != 0u) {
            uint2 tile = uint2(id%204u,id/204u)*10u + uint2(0u,rows.z);
            radiance += w*irradiance_image.SampleLevel(linearSampler,(tile+tileUV)*invDims,0);
        }
#endif
        norm+=w;
    }
    float3 mean=sum/max(norm,1e-20);
    radiance/=max(norm,1e-20);
    return norm>0 ? float4(2*mean*mean,1) : 0;
}
float3 ddgi_lighting(float3 p,float3 n,float3 geometric,SamplerState linearSampler,
                     float3 reflected,float roughness,out float4 sceneReflection) {
    uint2 dims;
    irradiance_image.GetDimensions(dims.x,dims.y);
    // Even the smallest DDGI grid spans a full row. Keep this width
    // constant for all linear probe loads, including the second cascade.
    const uint width = 2048u;
    if (dims.x != width) {
        sceneReflection=0;
        return 0;
    }
    dims.x = width;
    float4 desc=irradiance_image.Load(int3(0,0,0));
    uint3 counts=(uint3)clamp(desc.xyz,2,256);
    bool hemisphere = desc.w > 8;
    float tag = hemisphere ? desc.w - 8 : desc.w;
    bool directional = tag >= 5 && tag <= 8;
    if (directional) tag -= 4;
    bool two = tag==2 || tag==4;
    uint count=counts.x*counts.y*counts.z;
    uint levels=two ? 2u : 1u;
    uint headers=levels*16u;
    uint3 rows=ddgi_rows(levels*count,headers);
    if (!directional || roughness<=0.25 || roughness>=1.0) rows.z=0u;
#ifdef SASHIKO_DIAG_NO_DIRECTIONAL
    rows.z=0u;
#endif
    float2 tileUV=1.0+8.0*ddgi_uv(reflected);
    float edge;
    float4 radiance;
    float4 light=ddgi_level(p,n,geometric,dims,0u,counts,linearSampler,tileUV,rows,headers,0u,edge,radiance);
    float coverage=edge*light.w;
    if(two && (light.w<=0 || edge<1)) {
        float farEdge;
        float4 farRadiance;
        float4 farLight=ddgi_level(p,n,geometric,dims,16u,counts,linearSampler,tileUV,rows,headers,count,farEdge,farRadiance);
        if(farLight.w>0) {
            float t=coverage;
            coverage=lerp(farEdge,1.0,t);
            light.rgb=lerp(farLight.rgb,light.rgb,t);
            radiance=lerp(farRadiance,radiance,t);
        }
    }
    // The directional estimate replaces the old approximation. Empty
    // directions retain it, and the broadest lobes converge to E/pi.
    float diffuseWeight=smoothstep(0.25,0.80,roughness)*(1.0-radiance.a);
    float broad=smoothstep(0.45,1.0,roughness);
    float directionalWeight=smoothstep(0.25,0.45,roughness)*(1.0-broad);
    diffuseWeight+=radiance.a*broad;
    sceneReflection=float4(light.rgb*diffuseWeight+radiance.rgb*directionalWeight,0);
    // The map carries fine angular detail that a probe cannot reproduce.
    // In a forest its unmeasured part must not see the full open sky.
    if (hemisphere && camera.shadow_bias.w == 16.0) {
        float3 sky=irradiance_image.Load(int3(9,0,0)).rgb;
        float3 openLight=sky*saturate(0.5+0.5*n.y);
        // Both are E/pi. Bounces can raise the estimate but never amplify
        // the map. A black sky gives no evidence of occlusion.
        const float3 luma=float3(0.2126,0.7152,0.0722);
        float openY=dot(openLight,luma);
        float blocked=saturate((openY-dot(light.rgb,luma))/max(openY,1.e-6));
        float measured=saturate(diffuseWeight+radiance.a*directionalWeight);
        sceneReflection.rgb*=coverage;
        sceneReflection.a=coverage*lerp(measured,1.0,blocked);
        if (coverage < 1.0) light.rgb=lerp(openLight,light.rgb,coverage);
    }
    return light.rgb;
}
uint probe_index(float value, uint maximum) {
    return (uint)(value >= 0.0 ? min(value, (float)maximum) : 0.0);
}
// The original paired layout used tag 0. L2 stores the negated key count.
uint lighting_keys(float tag) {
    return tag == 0.0 ? 2u : clamp(probe_index(abs(tag),16u),1u,16u);
}
float3 probe_coefficient(uint at_key, uint coefficients, float mix, uint2 dims) {
    float3 value = probe_load(at_key, dims).rgb;
    [branch] if (mix > 0.0) {
        value = lerp(value, probe_load(at_key + coefficients, dims).rgb, mix);
    }
    return value;
}
float3 sample_probe_volume(uint2 dims, float4 bounds, float3 f, float3 n, float3 geometric_normal, float4 layout,
                           uint header, uint stride, uint coefficients, uint key, float mix) {
    uint maximum = dims.x * dims.y - 1u;
    if (any(f < 0.0) || any(f > 1.0)) {
        float3 sky = probe_load(2u+key, dims).rgb;
        if (mix > 0.0) sky = lerp(sky,probe_load(3u+key,dims).rgb,mix);
        return sky;
    }
    uint node_count = probe_index(layout.x, maximum / 3u);
    uint base = header + node_count * 3u;
    uint node = 0u;
    float size = bounds.w;
    [loop] for (uint depth = 0u; depth <= 10u; ++depth) {
        uint at = header + node * 3u;
        uint first = probe_index(probe_load(at, dims).x, node_count);
        if (first == 0u) {
            float4 ids0 = probe_load(at + 1u, dims);
            float4 ids1 = probe_load(at + 2u, dims);
            float3 sum = 0.0;
            float weights = 0.0;
            [loop] for (uint i = 0u; i < 8u; ++i) {
                float3 corner = float3(i & 1u, (i >> 1u) & 1u, i >> 2u);
                float3 trilinear = lerp(1.0 - f, f, corner);
                float weight = trilinear.x * trilinear.y * trilinear.z;
                uint id = probe_index(i < 4u ? ids0[i & 3u] : ids1[i & 3u], maximum / stride);
                uint p = base + stride * id;
                float3 delta = (f - corner) * size;
                delta -= float3(probe_load(p + 2u, dims).w, probe_load(p + 3u, dims).w,
                                probe_load(p + 4u, dims).w);
                float4 minus = probe_load(p, dims);
                weight *= saturate(minus.w);
                float3 neg = minus.rgb;
                float3 pos = probe_load(p + 1u, dims).rgb;
                // A first hit exactly at the receiver belongs to its front side.
                // Only move the visibility endpoint for probes behind that surface.
                // Preserve the original cell, trilinear coordinates and SH normal.
                float fade = max(size * 0.05, 1e-6);
                float3 distance = abs(delta);
                if (dot(delta, geometric_normal) > 0.0)
                    distance += max(sign(delta) * geometric_normal, 0.0) * fade;
                float3 depth_to_wall =
                    float3(delta.x >= 0.0 ? pos.x : neg.x, delta.y >= 0.0 ? pos.y : neg.y,
                           delta.z >= 0.0 ? pos.z : neg.z);
                float3 visibility =
                    saturate(1.0 + (depth_to_wall - distance) / fade);
                weight *= min(visibility.x, min(visibility.y, visibility.z));
                uint at_key = p + 2u + coefficients * key;
#ifdef FROXEL_INDIRECT
                // Isotropic volume lighting uses the spherical mean (L0),
                // with the same visibility, relocation and time keys.
                float3 sh = probe_coefficient(at_key,coefficients,mix,dims);
#else
                float3 sh = 0.0;
                [unroll] for (uint k = 0u; k < 4u; ++k) {
                    sh += probe_coefficient(at_key + k, coefficients, mix, dims) * float4(1.0, n)[k];
                }
                [branch] if (coefficients == 9u) {
                    float quadratic[5] = {
                        n.x * n.y, n.y * n.z, n.x * n.z,
                        n.x * n.x - n.y * n.y, 3.0 * n.z * n.z - 1.0
                    };
                    [unroll] for (uint k = 0u; k < 5u; ++k) {
                        sh += probe_coefficient(at_key + 4u + k, coefficients, mix, dims) * quadratic[k];
                    }
                }
#endif
                sum += sh * weight;
                weights += weight;
            }
            if (baked_debug() == 2u)
                return float3(0.08, 0.25 + 0.07 * depth, 0.8);
            if (baked_debug() == 3u)
                return saturate(weights).xxx;
            return max(sum / max(weights, 1e-6), 0.0);
        }
        uint3 side = (uint3)step(0.5, f);
        node = min(first + side.x + 2u * side.y + 4u * side.z, node_count);
        f = saturate(2.0 * f - (float3)side);
        size *= 0.5;
    }
    return 0.0;
}

float3 probe_irradiance(float3 position, float3 n, float3 geometric_normal, float blend) {
    uint2 dims;
    irradiance_image.GetDimensions(dims.x, dims.y);
    float4 bounds = probe_load(0, dims);
    float3 f = (position - bounds.xyz) / max(bounds.w, 1e-20);
    float4 layout = probe_load(1,dims);
    uint count = lighting_keys(layout.w);
    float phase = saturate(blend) * (count - 1u);
    uint key = (uint)phase;
    float mix = frac(phase);
    uint header = 2u + max(count,2u);
    uint coefficients = layout.w < 0.0 ? 9u : 4u;
    uint stride = 2u + coefficients * count;
    // At the first key, load SH from the same texels as the relocation vector.
    // Select once before traversal so every corner can reuse the same fetches.
    [branch] if (phase == 0.0) {
        return sample_probe_volume(dims,bounds,f,n,geometric_normal,layout,header,stride,coefficients,0u,0.0);
    }
    return sample_probe_volume(dims,bounds,f,n,geometric_normal,layout,header,stride,coefficients,key,mix);
}
