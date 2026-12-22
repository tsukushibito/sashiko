#ifndef SASHIKO_GROUND_PAGES
#define SASHIKO_GROUND_PAGES

// Specialization of virtual_texture.hlsli for GroundPages. Binding guarantees
// one clamped, four-plane linear RGBA8 atlas with its directory at word zero.
// AtlasLayout aligns rows to 128 texels. Divide in groups of 128, at the
// group centre: even at the largest u16 node index there are only 2^17
// groups. The half-group margin keeps roundoff away from row boundaries.
uint ground_word(Texture2D<float4> atlas, uint2 dims, float invCols, uint word) {
    uint row=uint((float(word>>7u)+.5)*invCols);
    float2 v=atlas.Load(int3(word-row*dims.x,dims.y-min(row+1u,dims.y),0)).rg;
    return uint(dot(round(v*255.),float2(1.,256.)));
}
VtLocation ground_resolve(Texture2D<float4> atlas, uint2 dims, UvGradient world) {
    float invCols=128./float(dims.x);
    uint2 low=uint2(ground_word(atlas,dims,invCols,0u),ground_word(atlas,dims,invCols,1u));
    uint high=ground_word(atlas,dims,invCols,2u);
    uint flags=ground_word(atlas,dims,invCols,3u);
    uint2 pixels=max(low | (uint2(high&255u,high>>8u)<<16u),1u);
    uint root=min(flags&31u,16u);
    float2 dx=world.dx*float2(pixels), dy=world.dy*float2(pixels);
    uint mip=min(root,uint(.5*log2(max(1.,max(dot(dx,dx),dot(dy,dy))))));
    float2 unit=saturate(world.uv);
    uint side=128u<<((flags>>5u)&1u);
    uint inner=side-8u;
    uint2 at=min(uint2(unit*float2(pixels)),pixels-1u);
    // Keep divisors constant for both supported page sizes and their gutters.
    uint3 pages=uint3(at,pixels.x-1u);
    uint3 index=side==128u ? pages/120u : pages/248u;
    uint2 leaf=index.xy;
    uint last=index.z;

    // Walk 16x16 nodes. A miss retries the exact parent. Slot zero holds
    // the pinned root, including for single-page terrains.
    uint slot=0u;
    [loop] for(;mip<root;++mip) {
        uint2 tile=leaf>>mip;
        uint head=ground_word(atlas,dims,invCols,4u+mip);
        uint shift=(head>>14u)*4u;
        uint2 top=tile>>shift;
        uint cols=(last>>(mip+shift))+1u;
        // Only the first address is not already a u16 node plus a byte.
        uint first=min((head&16383u)+top.y*cols+top.x,0xffffffu);
        uint entry=ground_word(atlas,dims,invCols,first);
        [loop] while(shift>0u && entry!=0u) {
            shift-=4u;
            uint2 local=(tile>>shift)&15u;
            entry=ground_word(atlas,dims,invCols,entry*256u+local.y*16u+local.x);
        }
        if(entry!=0u) { slot=entry-1u; break; }
    }

    VtLocation p;
    p.side=side;
    p.planes=4u;
    p.resolution=float2(max(pixels>>mip,1u));
    float2 pos=clamp(unit*p.resolution,.5,p.resolution-.5);
    uint row=uint((float(slot)+.5)*float(side>>7u)*invCols);
    uint2 origin=uint2(slot*side-row*dims.x,row*side*p.planes);
    p.texel=float2(origin+4u)+pos-float2((leaf>>mip)*inner);
    return p;
}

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
GroundSite ground_page_site(float2 uv, Texture2D<float4> grid, Texture2D<float4> details,
                            SamplerState ds, float4 mask) {
    uint2 dims, ext;
    grid.GetDimensions(dims.x,dims.y);
    details.GetDimensions(ext.x,ext.y);
    // See ground_page.comp.hlsl. One extra row distinguishes the streamed
    // pair from ordinary four-texels-per-cell images and packed meadows.
    if((dims.y&3u)==1u && dims.y>=65u && dims.x>=18u && all(dims==ext)) {
        uint n=clamp(uint(round(grid.Load(int3(0,dims.y-1u,0)).x*255.)),1u,64u);
        uint pitch=dims.x/6u;
        float2 p=saturate(uv)*n;
        uint2 key=min(uint2(p),n-1u);
        uint2 entry=min(key+uint2(0,dims.y-65u),dims-1u);
        uint slot=uint(round(grid.Load(int3(entry,0)).x*255.));
        float side=max(1.,float(dims.y)-65.-4.*pitch);
        float2 pixel=float2(0,4u*pitch)+clamp(uv*side,.5,side-.5);
        if(slot>0u && slot<=24u) {
            uint2 tile=uint2((slot-1u)%6u,(slot-1u)/6u);
            pixel=tile*pitch+1u+(p-key)*(pitch-2u);
        }
        float2 translated=pixel/float2(dims);
        GroundSite result;
        result.meadow=0.;
        result.mask=grid.SampleLevel(ds,translated,0);
        result.detail=details.SampleLevel(ds,translated,0);
        return result;
    }
    return ground_site(uv,grid,details,ds,mask,false);
}

MaterialClosure ground_pages(MaterialClosure bed, MaterialFrame f, float3 view, UvGradient chart,
    UvGradient world, GroundSite surface_data, float4 water, Texture2D<float4> pages, SamplerState ps) {
#ifdef SASHIKO_DIAG_NO_COVER
    return bed;
#else
    uint2 physical;
    float4 mask=surface_data.mask, site=surface_data.detail, meadow=surface_data.meadow;
    float span=max(length(chart.dx),length(chart.dy))*.8;
    float canopy=ground_canopy(meadow.a,abs(dot(view,f.n)),span);
    float fraction=dot(mask,1.0.xxxx)+site.x;
    if(fraction<.001 && canopy<=0.) return bed;
    pages.GetDimensions(physical.x,physical.y);
    VtLocation p=ground_resolve(pages,physical,world);
    float2 scale=1./float2(physical);
    [branch] if(span<.005) {
        float height=pages.SampleLevel(ps,vt_plane(p,3u)*scale,0.).a;
        // A floored odd mip can start a fraction of a texel before the
        // nominal gutter. Keep both bilinear taps in this physical slot.
        float2 first=floor(p.texel/float(p.side))*float(p.side)+.5;
        float2 shift=ground_shift(f,view,chart,world,span,height,p.resolution);
        p.texel=clamp(p.texel+shift,first,first+float(p.side-1u));
    }
    float4 wet=pages.SampleLevel(ps,vt_plane(p,3u)*scale,0.);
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
