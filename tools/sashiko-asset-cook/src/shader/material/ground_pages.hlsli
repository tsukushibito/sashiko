#ifndef SASHIKO_GROUND_PAGES
#define SASHIKO_GROUND_PAGES

// Project the material's UV1 parallax back into UV0, in resident texels.
float2 ground_shift(MaterialFrame f, float3 view, UvGradient chart, UvGradient site,
                    float span, float height, float2 resolution) {
    float3 eye=float3(dot(view,f.t),dot(view,f.b),abs(dot(view,f.n)));
    float fade=(1.-smoothstep(.001,.005,span))*smoothstep(.12,.45,eye.z);
    float2 offset=eye.xy/max(.35,eye.z)*(.006*1.25*fade*(height-.5));
    float determinant=chart.dx.x*chart.dy.y-chart.dx.y*chart.dy.x;
    if(abs(determinant)<1.e-12) return 0.;
    float2 screen=float2(dot(offset,float2(chart.dy.y,-chart.dy.x)),
                         dot(offset,float2(-chart.dx.y,chart.dx.x)))/determinant;
    return clamp((screen.x*site.dx+screen.y*site.dy)*resolution,-3.5,3.5);
}
MaterialClosure ground_pages(MaterialClosure bed, MaterialFrame f, float3 view, UvGradient chart,
    UvGradient world, float4 mask, Texture2D<float4> weights, Texture2D<float4> details,
    SamplerState ds, float4 water, Texture2D<float4> pages, SamplerState ps) {
#ifdef SASHIKO_DIAG_NO_COVER
    return bed;
#else
    uint2 dims, ext, physical;
    weights.GetDimensions(dims.x,dims.y);
    details.GetDimensions(ext.x,ext.y);
    float2 site_uv=clamp(world.uv*dims,.5,float2(dims)-.5)/float2(ext);
    float4 site=details.SampleLevel(ds,site_uv,0);
    float span=max(length(chart.dx),length(chart.dy))*.8;
    float4 meadow=0.;
    if(any(ext!=dims))
        meadow=details.SampleLevel(ds,site_uv+1.-float2(dims)/float2(ext),0);
    float canopy=meadow.a*smoothstep(.012,.060,span);
    float fraction=dot(mask,1.0.xxxx)+site.x;
    if(fraction<.001 && canopy<=0.) return bed;
    pages.GetDimensions(physical.x,physical.y);
    VtLocation p=vt_resolve(pages,physical,1u,0u,world.uv,world.dx,world.dy);
    float2 scale=1./float2(physical);
    float4 wet=pages.SampleLevel(ps,vt_plane(p,3u)*scale,0.);
    [branch] if(span<.005) {
        // A floored odd mip can start a fraction of a texel before the
        // nominal gutter. Keep both bilinear taps in this physical slot.
        float2 first=floor(p.texel/float(p.side))*float(p.side)+.5;
        float2 shift=ground_shift(f,view,chart,world,span,wet.a,p.resolution);
        p.texel=clamp(p.texel+shift,first,first+float(p.side-1u));
        wet=pages.SampleLevel(ps,vt_plane(p,3u)*scale,0.);
    }
    float4 c=pages.SampleLevel(ps,vt_plane(p,0u)*scale,0.);
    float4 n=pages.SampleLevel(ps,vt_plane(p,1u)*scale,0.);
    float4 loss=pages.SampleLevel(ps,vt_plane(p,2u)*scale,0.);
    // The two wetting curves are linearly combined in the producer.
    float damp=max(water.x,site.w);
    float2 absorb=loss.xy*damp+loss.zw*sqrt(damp);
    float film=saturate(water.y*wet.b*2.);
    float3 color=c.rgb*c.rgb*(.68+.52*site.y)*(1.-absorb.x);
    float r=lerp(c.a*(1.-absorb.y),.24,film);
    float2 xy=lerp(n.xy,wet.xy,film)*2.-1.;
    float3 normal=float3(xy,sqrt(saturate(1.-dot(xy,xy))));
#ifdef SASHIKO_DIAG_NO_NORMAL
    normal=float3(0.,0.,1.);
#endif
    MaterialClosure organic=material_base(f,normal,color,0.,r,lerp(1.47,1.333,water.y),
        1.,1.,lerp(1.,n.z,.74),0.,0u,r);
    float cover=saturate(fraction+min(fraction,1.-saturate(fraction))*(2.*n.w-1.));
    MaterialClosure substrate=interpolate_closure(bed,organic,cover);
    float3 meadow_color=meadow.rgb*meadow.rgb*(1.-.33*damp);
    MaterialClosure stems=material_base(f,normal,meadow_color,0.,.76,1.47,1.,1.,.9,0.,0u,.76);
    return interpolate_closure(substrate,stems,canopy);
#endif
}
#endif
