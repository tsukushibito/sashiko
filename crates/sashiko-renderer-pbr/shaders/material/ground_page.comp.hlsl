// Generate one VT page. Every invocation in the first quarter of the grid
// computes the four planes together, including their repeated gutters.
#include "uv_gradient.hlsli"
#include "ground_grain.hlsli"

cbuffer Page : register(b0,space0) {
    uint2 page;
    uint2 pixels; // virtual extent of this mip
    uint2 cells;
    uint gutter;
    uint inner;
};
Texture2D<float4> colors : register(t1,space0);
Texture2D<float4> relief : register(t2,space0);
Texture2D<float4> weights : register(t3,space0);
Texture2D<float4> details : register(t4,space0);
Texture2D<float4> lattice : register(t5,space0);
SamplerState linear_clamp : register(s6,space0);
#ifdef __spirv__
[[vk::image_format("rgba8")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<unorm float4> target : register(u0,space1);

// The coarse grid has one UV1 pair per vertex. A cell containing extra
// triangles also points at a local 9x9 lattice. Follow the mesh diagonal,
// not a bilinear approximation that would swim across sloping triangles.
UvGradient grain_chart(float2 uv, uint2 limit, uint2 origin, uint2 count, uint2 density) {
    float2 at=float2(uv.x,1.-uv.y)*float2(count);
    uint2 cell=min(uint2(at),count-1u);
    float2 f=at-float2(cell);
    cell+=origin;
    float4 base=lattice.Load(int3(cell,0));
    float2 step_uv=float2(density)/float2(pixels);
    if(base.w>0. && all(base.zw>=0.) && all(base.zw+9.<=float2(limit-origin))) {
        float2 sub=f*8.;
        uint2 pos=min(uint2(sub),7u);
        cell=origin+uint2(base.zw)+pos;
        f=sub-float2(pos);
        step_uv*=8.;
    }
    float2 a=lattice.Load(int3(cell,0)).xy;
    float2 b=lattice.Load(int3(cell+uint2(1,0),0)).xy;
    float2 c=lattice.Load(int3(cell+uint2(0,1),0)).xy;
    float2 d=lattice.Load(int3(cell+1u,0)).xy;
    bool upper=f.x+f.y>1.;
    float2 x=upper?d-c:b-a;
    float2 z=upper?d-b:c-a;
    UvGradient result;
    result.uv=upper ? d-x*(1.-f.x)-z*(1.-f.y) : a+x*f.x+z*f.y;
    result.dx=x*step_uv.x;
    result.dy=-z*step_uv.y;
    return result;
}

float2 unit_xy(float3 n) {
    return n.xy*rsqrt(max(dot(n,n),1.e-10))*.5+.5;
}

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 size;
    target.GetDimensions(size.x,size.y);
    if(any(id.xy>=size)) return;
    uint2 bounds,material_size;
    lattice.GetDimensions(bounds.x,bounds.y);
    relief.GetDimensions(material_size.x,material_size.y);
    if(any(cells==0u) || any(pixels==0u) ||
       any(material_size<uint2(4101,2050))) {
        target[id.xy]=0.;
        return;
    }
    uint stride=(size.y+3u)/4u;
    if(id.y>=stride) return;
    uint2 global=page*inner+id.xy;
    uint2 texel=min(max(global,gutter)-gutter,pixels-1u);
    float2 uv=(float2(texel)+.5)/float2(pixels);
    uint2 dims,ext;
    weights.GetDimensions(dims.x,dims.y);
    details.GetDimensions(ext.x,ext.y);
    float2 local=uv, mask_uv=uv;
    uint2 origin=0, count=cells, density=cells;
    float2 detail_uv=clamp(uv*dims,.5,float2(dims)-.5)/float2(ext);
    // Streamed inputs have four rows of six padded tiles, an overview,
    // a 64x64 directory and a header. Fixed masks have a multiple of four rows.
    if((dims.y&3u)==1u && dims.y>=65u && dims.x>=18u) {
        uint n=clamp(uint(round(weights.Load(int3(0,dims.y-1u,0)).x*255.)),1u,64u);
        uint pitch=dims.x/6u;
        uint side=(pitch-2u)/4u;
        uint small=(dims.y-65u-min(dims.y-65u,4u*pitch))/4u;
        uint2 key=min(uint2(uv*n),n-1u);
        uint2 entry=min(key+uint2(0,dims.y-65u),dims-1u);
        uint slot=uint(round(weights.Load(int3(entry,0)).x*255.));
        // Coarser mips are independent of transient slot residency.
        if(pixels.x>120u*n && slot>0u && slot<=24u && bounds.y>small) {
            uint2 tile=uint2((slot-1u)%6u,(slot-1u)/6u);
            local=saturate(uv*n-float2(key));
            mask_uv=(tile*pitch+1u+local*(pitch-2u))/float2(dims);
            count=side;
            origin=tile*uint2(side+1u,(bounds.y-small-1u)/4u);
        } else {
            count=density=small;
            origin.y=bounds.y-min(bounds.y,small+1u);
            mask_uv=(float2(0,4u*pitch)+clamp(uv*(4u*small),.5,4.*small-.5))/float2(dims);
        }
        detail_uv=mask_uv;
    }
    if(any(count==0u) || any(origin>=bounds) || any(count>=bounds-origin)) {
        for(uint y=id.y;y<size.y;y+=stride) target[uint2(id.x,y)]=0.;
        return;
    }
    float4 site=details.SampleLevel(linear_clamp,detail_uv,0);
    float4 mask=weights.SampleLevel(linear_clamp,mask_uv,0);
    float w[5]={mask.x,mask.y,mask.z,mask.w,site.x};
    float fraction=dot(mask,1.0.xxxx)+site.x;
    UvGradient chart=grain_chart(local,bounds,origin,count,density);
    float sum=0.,ao=0.,height=0.,film=0.;
    float4 base=0.,loss=0.;
    float3 dry_n=0.,wet_n=0.;
    [unroll] for(uint k=0;k<5;k++) {
        [branch] if(w[k]>.0001) {
            GroundGrain g=ground_grain(k,chart,site.z,0.,false,colors,linear_clamp,relief,linear_clamp);
            float4 h=g.relief;
            float4 a=g.response, s=g.surface;
            float amount=w[k]*exp2((h.b-.5)*3.);
            sum+=amount;
            ao+=amount*h.a;
            // The direct path offsets both patches using the height of
            // the first patch. Preserve that phase where one layer wins.
            height+=w[k]*g.unshifted;
            float rough=max(.38,g.color.a);
            base+=amount*float4(g.color.rgb,rough);
            float2 tangent=(h.rg*2.-1.)*s.w*2.;
            float2 d=tangent*1.19, m=tangent*.71;
            dry_n+=amount*float3(d,sqrt(saturate(1.-dot(d,d))));
            wet_n+=amount*float3(m,sqrt(saturate(1.-dot(m,m))));
            // Store the linear and capillary coefficients independently.
            float2 response=amount*s.xy*a.z*(1.28-.48*h.b);
            loss+=float4(response*(1.-a.w),response*a.w);
            film+=amount*s.z*(1.15-.45*h.b);
        }
    }
    float inv=rcp(max(sum,1.e-5));
    float bias=clamp(log2(max(sum/max(fraction,1.e-5),.01)),-1.,1.);
    // Encode linear albedo under a square root for dark ground samples.
    target[id.xy]=float4(sqrt(max(base.rgb*inv,0.)),base.a*inv);
    uint2 dest=id.xy+uint2(0,stride);
    if(dest.y<size.y) target[dest]=float4(unit_xy(dry_n),ao*inv,.5+.5*bias);
    dest.y+=stride;
    if(dest.y<size.y) target[dest]=loss*inv;
    dest.y+=stride;
    if(dest.y<size.y) target[dest]=float4(unit_xy(wet_n),film*inv,height/max(fraction,1.e-5));
}
