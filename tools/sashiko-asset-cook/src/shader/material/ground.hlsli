#ifndef SASHIKO_GROUND_COVER
#define SASHIKO_GROUND_COVER
#include "ground_grain.hlsli"
MaterialClosure ground_cover(MaterialClosure bed, MaterialFrame f, float3 view,
    UvGradient chart, float4 mask, float2 world_uv, Texture2D<float4> details, SamplerState ds, Texture2D<float4> weights_map, float4 water,
    Texture2D<float4> colors, SamplerState cs, Texture2D<float4> relief, SamplerState rs) {
#ifdef SASHIKO_DIAG_NO_COVER
    return bed;
#else
    // Optional second page shares the same sampler and descriptor as
    // site detail. Clamp each page independently at terrain edges.
    uint w,h,sw,sh;
    weights_map.GetDimensions(w,h);
    details.GetDimensions(sw,sh);
    float2 dims=float2(w,h);
    float2 site_uv=clamp(world_uv*dims,.5,dims-.5)/float2(sw,sh);
    float4 site=details.SampleLevel(ds,site_uv,0);
    float4 meadow=0.;
    if(w!=sw || h!=sh)
        meadow=details.SampleLevel(ds,site_uv+1.-dims/float2(sw,sh),0);
    float fraction=dot(mask,1.0.xxxx)+site.x;
    // The clumps fade to a diffuse footprint. Keep the wet substrate,
    // micro-relief and rut lighting between stems.
    float span=max(length(chart.dx),length(chart.dy))*.8;
    float canopy=meadow.a*smoothstep(.012,.060,span);
    if(fraction<0.001 && canopy<=0.) return bed;
    float3 eye=float3(dot(view,f.t),dot(view,f.b),abs(dot(view,f.n)));
    float footprint=max(length(chart.dx),length(chart.dy))*.8;
    float close=1.-smoothstep(.001,.005,footprint);
    float fade=close*smoothstep(.12,.45,eye.z);
    float2 parallax=eye.xy/max(.35,eye.z)*.006*fade;
    float weights[5]={mask.x,mask.y,mask.z,mask.w,site.x};
    float3 albedo=0.,normal=0.;
    float ao=0.,rough=0.,sum=0.;
    // Explicit derivatives keep atlas borders and subpixel blades stable
    // across divergent masks in both raster and compute material evaluation.
    [unroll] for(uint k=0;k<5;k++){
        float w=weights[k];
        [branch] if(w>.0001){
            GroundGrain grain=ground_grain(k,chart,site.z,parallax,fade>0.,colors,cs,relief,rs);
            float4 a=grain.response,surface=grain.surface,c=grain.color,h=grain.relief;
            float damp=max(water.x,site.w);
            damp=lerp(damp,sqrt(damp),a.w);
            float wet=saturate(damp*a.z*(1.28-.48*h.b));
            float film=saturate(water.y*surface.z*2.*(1.15-.45*h.b));
            float weight=w*exp2((h.b-.5)*3.);
            // Damp organics absorb more light. Only continuous water smooths
            // the microscopic normals enough to make a sharp reflection.
            albedo+=weight*c.rgb*(1.-surface.x*wet);
            float2 xy=(h.rg*2.-1.)*lerp(1.19,.71,film)*surface.w*2.;
            normal+=weight*float3(xy,sqrt(saturate(1.-dot(xy,xy))));
            rough+=weight*lerp(max(.38,c.a)*(1.-surface.y*wet),.24,film);
            ao+=weight*h.a;
            sum+=weight;
        }
    }
    float inv=rcp(max(sum,1.e-5));
    float3 color=albedo*inv*(.68+.52*site.y);
    float r=rough*inv;
#ifdef SASHIKO_DIAG_NO_NORMAL
    normal=float3(0.,0.,1.);
#endif
    MaterialClosure organic=material_base(f,unit_or(normal,float3(0,0,1)),color,0.,r,
        lerp(1.47,1.333,water.y),1.,1.,lerp(1.,ao*inv,.74),0.,0u,r);
    float cover=ground_fraction(fraction,sum);
    MaterialClosure substrate=interpolate_closure(bed,organic,cover);
    float3 meadow_color=meadow.rgb*meadow.rgb*(1.-.33*max(water.x,site.w));
    MaterialClosure stems=material_base(f,unit_or(normal,float3(0,0,1)),meadow_color,0.,.76,1.47,1.,1.,.9,0.,0u,.76);
    return interpolate_closure(substrate,stems,canopy);
#endif
}
#endif
