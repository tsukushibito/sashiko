#include "virtual_shadow_math.hlsli"
int2 virtual_origin(uint level) {
    return asint(camera.shadow_view_projection[1+level/4][level%4].xy);
}
uint virtual_page_entry(uint level,uint2 page) {
    float4 value=sun_pages.Load(int3(page.x/4,level*128+page.y,0));
    return uint(value[page.x%4]);
}
float virtual_compare(float2 uv,float reference) {
    return sun_atlas.SampleCmpLevelZero(shadow_compare,uv,reference);
}
#ifdef SASHIKO_QUALITY
static float4 quality_sun=float4(1.,0.,0.,0.);
#endif
#define SASHIKO_HEIGHT_MAP sun_heights
#include "distant_sun.hlsli"
#include "virtual_shadow_lookup.hlsli"
float surface_visibility(float3 p) {
    if(camera.environment.w<=0. || camera.shadow_splits.w>=0.)return 1.;
    uint2 atlas,table;
    sun_atlas.GetDimensions(atlas.x,atlas.y);
    sun_pages.GetDimensions(table.x,table.y);
    if(any(atlas!=4096) || any(table!=uint2(32,1024)))return 1.;
    return virtual_visibility(p,float3(0,1,0),float4(camera.eye.xyz,-camera.shadow_splits.w),
        camera.shadow_view_projection[0][0],camera.shadow_view_projection[0][1].xyz,
        camera.shadow_view_projection[0][2],camera.shadow_view_projection[0][3]);
}
