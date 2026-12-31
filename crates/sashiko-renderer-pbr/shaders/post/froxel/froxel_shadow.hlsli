// The volume has no geometric surface. Use the constant receiver bias and
// point depth at the sample, then accumulate visibility across jittered frames.
Texture2D<float> shadow0 : register(t6,space0);
Texture2D<float4> shadow1 : register(t7,space0);
Texture2D<float4> shadow2 : register(t8,space0);
Texture2D<float> shadow3 : register(t9,space0);

float fog_cascade(uint i, float3 world) {
    i = min(i,3u);
    float4 p = mul(float4(world,1.),camera.shadow_view_projection[i]);
    if (!(p.w > 0.)) return 1.;
    float3 q = p.xyz/p.w;
    float2 uv = q.xy*0.5+0.5;
    if (!all(uv >= 0.) || !all(uv <= 1.) || !(q.z >= 0. && q.z <= 1.)) return 1.;
    uint2 size;
    if (i==0u) shadow0.GetDimensions(size.x,size.y);
    else if (i==1u) shadow1.GetDimensions(size.x,size.y);
    else if (i==2u) shadow2.GetDimensions(size.x,size.y);
    else shadow3.GetDimensions(size.x,size.y);
    int3 at = int3(min(uint2(uv*size),size-1u),0);
    float d;
    if (i==0u) d=shadow0.Load(at);
    else if (i==1u) d=shadow1.Load(at).r;
    else if (i==2u) d=shadow2.Load(at).r;
    else d=shadow3.Load(at);
    return q.z-camera.shadow_texel_world[i]*camera.shadow_depth_scale[i]*camera.shadow_bias.x <= d ? 1. : 0.;
}

#include "virtual_shadow_math.hlsli"
#define SASHIKO_HEIGHT_MAP shadow2
#include "distant_sun.hlsli"

float fog_virtual(float3 world, out float missing) {
    missing = 0.;
    float distance_m = length(world-eye.xyz);
    float weight = distant_weight(distance_m);
    float far_visibility = 1.;
    if (weight > 0.) far_visibility = distant_visibility(world);
    if (weight >= 1.) return far_visibility;
    if (!(distance_m <= -camera.shadow_splits.w)) return 1.;
    uint2 atlas, table;
    shadow0.GetDimensions(atlas.x,atlas.y);
    shadow1.GetDimensions(table.x,table.y);
    if (any(atlas != 4096u) || any(table != uint2(32,1024))) return 1.;
    float4 x = camera.shadow_view_projection[0][0];
    float3 y = camera.shadow_view_projection[0][1].xyz;
    float4 bias = camera.shadow_view_projection[0][3];
    float depth = dot(float4(world,1.),camera.shadow_view_projection[0][2]);
    if (!(depth >= 0. && depth <= 1.)) return 1.;
    float2 uv = float2(dot(x.xyz,world),dot(y,world));
    [loop] for (uint level=virtual_receiver_level(distance_m*x.w); level<8u; ++level) {
        int2 origin = asint(camera.shadow_view_projection[1u+level/4u][level%4u].xy);
        float2 texel = virtual_page_texel(uv,level,origin);
        if (!all(texel >= 0.) || !all(texel < 16384.)) continue;
        uint2 page = uint2(texel) >> 7;
        float4 entries = shadow1.Load(int3(page.x/4u,level*128u+page.y,0));
        float value = entries[page.x%4u];
        if (!(value >= 1. && value <= VSM_CAPACITY)) continue;
        uint2 at = virtual_tile_origin(uint(value)-1u)+VSM_GUTTER+(uint2(texel)&127u);
        float reference = depth-bias.x*bias.w*(float(1u<<level)/3200.);
        return lerp(reference <= shadow0.Load(int3(at,0)) ? 1. : 0., far_visibility, weight);
    }
    missing = 1.;
    if (camera.shadow_view_projection[3][3].w > 0.)
        return weight > 0. ? far_visibility : distant_visibility(world);
    return 1.;
}

float fog_visibility(float3 world, float z, out float missing) {
    missing = 0.;
    if (!(camera.environment.w > 0.)) return 1.;
    if (camera.shadow_splits.w < 0.) return fog_virtual(world,missing);
    if (z < camera.eye.w || z > camera.shadow_splits.w) return 1.;
    uint i = z<=camera.shadow_splits.x ? 0u : (z<=camera.shadow_splits.y ? 1u :
             (z<=camera.shadow_splits.z ? 2u : 3u));
    float v = fog_cascade(i,world);
    float start = i==0u ? camera.eye.w : camera.shadow_splits[max(1u,i)-1u];
    float end = camera.shadow_splits[i];
    float width = max((end-start)*saturate(camera.camera_forward_blend.w),1.e-6);
    float weight = saturate(1.-(end-z)/width);
    if (weight > 0.) v = lerp(v,i<3u ? fog_cascade(i+1u,world) : 1.,weight);
    return v;
}
