// Included after the shared material and lighting evaluation in pbr.frag.
#include "pixel_list.hlsli"
#include "raster_vertex.hlsli"
#include "transforms.hlsli"

ByteAddressBuffer vertices : register(t9, space0);
ByteAddressBuffer indices : register(t10, space0);
ByteAddressBuffer lightmap_vertices : register(t11, space0);
#include "visible_slot.hlsli"

struct VertexData {
    float4 clip;
    float3 world;
    float3 normal;
    float4 tangent;
    float2 uv;
    float2 uv1;
    float3 chart;
};

VertexData reconstruct_vertex(uint index, uint stride, uint chart_stride, bool model_space,
                              TransformRows model, TransformRows normal) {
    VertexData v = (VertexData)0;
    uint at = index * stride;
    v.world = asfloat(vertices.Load3(at));
    v.normal = asfloat(vertices.Load3(at+12u));
#ifndef SASHIKO_NO_TANGENT
    v.tangent = asfloat(vertices.Load4(at+24u));
#endif
    v.uv = asfloat(vertices.Load2(at+40u));
#ifdef SASHIKO_UV1
    v.uv1 = asfloat(vertices.Load2(at+48u));
#endif
    if (chart_stride != 0u) {
        v.chart.xy = asfloat(lightmap_vertices.Load2(index*chart_stride));
        if (chart_stride == 12u) v.chart.z = asfloat(lightmap_vertices.Load(index*chart_stride+8u));
    }
    if (model_space) {
        transform_mesh_uv(v.world,v.uv,normal.z.w);
        v.world = transform_position(model,v.world);
        v.normal = transform_direction(normal,v.normal);
#ifndef SASHIKO_NO_TANGENT
        v.tangent.xyz = transform_direction(model,v.tangent.xyz);
        if (transform_is_mirrored(normal.x.w) != 0u) v.tangent.w = -v.tangent.w;
#endif
    }
    v.clip = project_scene(camera.view_projection, v.world);
    return v;
}

#include "barycentric.hlsli"

#define INTERPOLATE(field, bary) (a.field*(bary).x + b.field*(bary).y + c.field*(bary).z)
#define GRADIENT(field) float4(INTERPOLATE(field,w.dx),INTERPOLATE(field,w.dy))

[numthreads(64,1,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    uint slot;
    uint4 header;
    uint2 p,size,id;
    if (!locate_pixel(tid.xy,slot,header,p,size,id)) return;
    uint4 layout = draw.Load4(16u);
    uint stride = layout.z == 56u ? 56u : 48u;
#ifdef SASHIKO_UV1
    stride = 56u;
#endif
    uint chart = layout.y == 8u || layout.y == 12u ? layout.y : 0u;
    uint ib, vb, uvb, models;
    BYTE_SIZE(indices,2,ib);
    BYTE_SIZE(vertices,1,vb);
    BYTE_SIZE(lightmap_vertices,3,uvb);
    BYTE_SIZE(transform_table,0,models);
    uint primitive = id.y & 0x7fffffffu;
    if (header.w >= ib/4u || primitive >= (ib/4u-header.w)/3u) return;
    uint3 index = indices.Load3((header.w+3u*primitive)*4u);
    uint last = max(max(index.x,index.y),index.z);
    if (last >= vb/stride || (chart != 0u && last >= uvb/max(chart,1u))) return;
    bool transformed = layout.w != 0u;
    TransformRows model = (TransformRows)0;
    TransformRows normal = (TransformRows)0;
    if (transformed) {
        uint instance = id.x & 1023u;
        if (instance >= models/96u) return;
        model = load_transform_rows(instance*96u);
        normal = load_transform_rows(instance*96u+48u);
    }

    VertexData a = reconstruct_vertex(index.x,stride,chart,transformed,model,normal);
    VertexData b = reconstruct_vertex(index.y,stride,chart,transformed,model,normal);
    VertexData c = reconstruct_vertex(index.z,stride,chart,transformed,model,normal);
    float2 center = float2(p)+0.5;
    Weights w = weights_at(a.clip,b.clip,c.clip,center,size);
    float4 clip = INTERPOLATE(clip,w.center);
    float inv_w = abs(clip.w)>1.e-30 ? rcp(clip.w) : 0.;
    PixelInput input = (PixelInput)0;
    input.pixel = float4(center,clip.z*inv_w,inv_w);
    input.front_facing = (id.y & 0x80000000u)==0u;
    input.world_position = INTERPOLATE(world,w.center);
    input.world_normal = INTERPOLATE(normal,w.center);
#ifndef SASHIKO_NO_TANGENT
    input.world_tangent = INTERPOLATE(tangent,w.center);
#endif
#ifndef SASHIKO_NO_UV0
    input.texcoord = INTERPOLATE(uv,w.center);
#endif
#ifdef SASHIKO_UV1
    input.uv1 = INTERPOLATE(uv1,w.center);
#endif
    input.lightmap_uv = INTERPOLATE(chart.xy,w.center);
    input.lightmap_slot = layout.x + (uint)a.chart.z;
#ifdef SASHIKO_QUALITY
    if (transformed && chart == 0u) input.lightmap_slot = uint(abs(normal.x.w))-1u;
#endif
    Gradients grad;
#ifdef SASHIKO_TRIPLANAR
    grad.world_dx = INTERPOLATE(world,w.dx);
    grad.world_dy = INTERPOLATE(world,w.dy);
#endif
    grad.primary = GRADIENT(uv);
    grad.secondary = GRADIENT(uv1);
    grad.lightmap = GRADIENT(chart.xy);
    grad.plane = unit_or(cross(INTERPOLATE(world,w.dx),INTERPOLATE(world,w.dy)),float3(0,0,0));
    float3 depth = float3(a.clip.z,b.clip.z,c.clip.z)-input.pixel.z*float3(a.clip.w,b.clip.w,c.clip.w);
    grad.depth = float2(dot(w.dx,depth),dot(w.dy,depth))*inv_w;
#ifdef POST_SURFACE
    ShadedPixel result = shade_visible(input,grad);
    visible[slot].planes[0] = pack_color(result.hdr);
    visible[slot].planes[1] = pack_color(result.normal);
    visible[slot].planes[2] = pack_color(result.diffuse);
#if POST_SURFACE == 2
    visible[slot].planes[3] = pack_color(result.specular);
#elif defined(SASHIKO_QUALITY)
    visible[slot].planes[3] = pack_color(result.token);
    visible[slot].planes[4] = pack_color(result.sun);
#endif
#else
    visible[slot].planes[0] = pack_color(shade_visible(input,grad));
#endif
}
