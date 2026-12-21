#ifndef SASHIKO_GROUND_COVER
#define SASHIKO_GROUND_COVER
// One metre is 1.25 periods on the shared grain chart. Atlas tiles are
// 2048 square including a 64 texel wrapped border on each side.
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
            // Two RGBA8 texels per entry in the unused sixth atlas tile.
            // Read mip zero explicitly. Filtered material samples never enter it.
            float4 a=relief.Load(int3(4096+k,2048,0));
            float4 surface=relief.Load(int3(4096+k,2049,0));
            float width=max(.0625,dot(round(a.xy*255.),float2(1.,256.))/4096.);
            float2 cell=float2(k%3,k/3);
            float2 grid=float2(3.,2.);
            float2 uv=chart.uv*.8/width;
            // Smoothly change the phase between patches, never across a tile seam.
            uv+=float2(.19,-.13)*(site.z-.5);
            float2 scale=(.9375*.8/width)/grid;
            float2 dx=chart.dx*scale,dy=chart.dy*scale;
            float2 at=(cell+.03125+.9375*frac(uv))/grid;
            float4 h=relief.SampleGrad(rs,at,dx,dy);
            [branch] if(fade>0.){
                at=(cell+.03125+.9375*frac(uv+parallax*(h.b-.5)/width))/grid;
                h=relief.SampleGrad(rs,at,dx,dy);
            }
            float4 c=colors.SampleGrad(cs,at,dx,dy);
            // Crossfade a rotated patch, using height to retain distinct
            // cracks and leaf silhouettes at the transition. Rotate the
            // tangent normal back into the original frame as well.
            float alternate=smoothstep(.27,.69,site.z);
            [branch] if(alternate>0.){
                float2 off=uv+parallax*(h.b-.5)/width;
                float2 other=(cell+.03125+.9375*frac(float2(-off.y,off.x)+float2(.17,.41)))/grid;
                float2 sx=float2(-chart.dx.y,chart.dx.x)*scale;
                float2 sy=float2(-chart.dy.y,chart.dy.x)*scale;
                float4 b=relief.SampleGrad(rs,other,sx,sy);
                b.rg=float2(b.g,1.-b.r);
                alternate=smoothstep(0.,1.,alternate+min(alternate,1.-alternate)*2.4*(b.b-h.b));
                h=lerp(h,b,alternate);
                c=lerp(c,colors.SampleGrad(cs,other,sx,sy),alternate);
            }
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
    float cover=saturate(fraction+min(fraction,1.-saturate(fraction))*clamp(log2(max(sum/max(fraction,1.e-5),.01)),-1.,1.));
    MaterialClosure substrate=interpolate_closure(bed,organic,cover);
    float3 meadow_color=meadow.rgb*meadow.rgb*(1.-.33*max(water.x,site.w));
    MaterialClosure stems=material_base(f,unit_or(normal,float3(0,0,1)),meadow_color,0.,.76,1.47,1.,1.,.9,0.,0u,.76);
    return interpolate_closure(substrate,stems,canopy);
#endif
}
#endif
