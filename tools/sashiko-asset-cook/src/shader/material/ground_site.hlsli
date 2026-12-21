#ifndef SASHIKO_GROUND_SITE
#define SASHIKO_GROUND_SITE
struct GroundSite {
    float4 mask;
    float4 detail;
    float4 meadow;
};
// The hybrid reuses a substrate grid for dimensions and reads the mask
// from the second plane. Clamp each plane independently at terrain edges.
GroundSite ground_site(float2 uv, Texture2D<float4> grid, Texture2D<float4> details,
                       SamplerState ds, float4 mask, bool packed_mask) {
    uint2 dims, ext;
    grid.GetDimensions(dims.x,dims.y);
    details.GetDimensions(ext.x,ext.y);
    float2 at=clamp(uv*dims,.5,float2(dims)-.5)/float2(ext);
    GroundSite result;
    result.detail=details.SampleLevel(ds,at,0);
    result.mask=mask;
    result.meadow=0.;
    uint planes=packed_mask ? 2u : 1u;
    if(packed_mask) {
        float2 step_uv=float2(ext.x>dims.x ? dims.x : 0u, ext.y>dims.y ? dims.y : 0u)/float2(ext);
        result.mask=details.SampleLevel(ds,at+step_uv,0);
    }
    if(any(ext>planes*dims))
        result.meadow=details.SampleLevel(ds,at+1.-float2(dims)/float2(ext),0);
    return result;
}
#endif
