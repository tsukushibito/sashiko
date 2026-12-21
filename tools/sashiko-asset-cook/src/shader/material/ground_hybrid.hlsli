#ifndef SASHIKO_GROUND_HYBRID
#define SASHIKO_GROUND_HYBRID
MaterialClosure ground_hybrid(MaterialClosure bed, MaterialFrame f, float3 view,
    UvGradient chart, UvGradient world, GroundSite site, float4 water,
    Texture2D<float4> pages, SamplerState ps, Texture2D<float4> colors, SamplerState cs,
    Texture2D<float4> relief, SamplerState rs) {
    // Use the finer screen direction so grazing views keep lateral detail.
    // UV1 has 1.25 periods per metre. Derivatives are explicit on both paths.
    float span=min(length(chart.dx),length(chart.dy))*.8;
    const float begin=.0008, end=.00115;
    [branch] if(span>=end)
        return ground_pages(bed,f,view,chart,world,site,water,pages,ps);
    MaterialClosure direct=ground_cover(bed,f,view,chart,site,water,colors,cs,relief,rs);
    [branch] if(span<=begin) return direct;
    MaterialClosure cached=ground_pages(bed,f,view,chart,world,site,water,pages,ps);
    return interpolate_closure(direct,cached,smoothstep(begin,end,span));
}
#endif
