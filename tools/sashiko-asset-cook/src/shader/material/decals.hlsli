#ifndef SASHIKO_MATERIAL_DECALS
#define SASHIKO_MATERIAL_DECALS
// See sashiko_material::decal::Atlas. A material image is data, never
// trusted shader code. Clamp even indirect reads and cap work per pixel.
uint decal_word(Texture2D<float4> atlas, uint2 dims, uint address) {
    uint i = min(address, dims.x*dims.y-1u);
    uint4 b = uint4(round(saturate(atlas.Load(int3(i%dims.x,i/dims.x,0))) * 255.));
    return b.x | (b.y<<8u) | (b.z<<16u) | (b.w<<24u);
}
float3 decal_vector(Texture2D<float4> atlas, uint2 dims, uint i) {
    return asfloat(uint3(decal_word(atlas,dims,i),decal_word(atlas,dims,i+1u),
                         decal_word(atlas,dims,i+2u)));
}
MaterialClosure project_decals(MaterialClosure p, float3 geometric, float3 world,
        float3 dx, float3 dy, Texture2D<float4> atlas, SamplerState filtering,
        float receiver, float3 sequence) {
    uint2 dims;
    atlas.GetDimensions(dims.x,dims.y);
    if (decal_word(atlas,dims,5u) != 0x314c4344u) return p; // DCL1
    int2 origin = asint(uint2(decal_word(atlas,dims,0u), decal_word(atlas,dims,1u)));
    float scale = asfloat(decal_word(atlas,dims,2u));
    uint grid = decal_word(atlas,dims,3u);
    uint2 cells = uint2(grid & 65535u,grid>>16u);
    float2 cell = floor(world.xz*scale)-float2(origin);
    if (!(all(cell >= 0.) && all(cell < float2(cells)))) return p;
    uint entry = decal_word(atlas,dims,8u+uint(cell.y)*cells.x+uint(cell.x));
    uint count = min(entry>>24u,64u);
    if (count==0u) return p;
    uint shape = decal_word(atlas,dims,4u);
    uint edge = shape & 65535u;
    if (edge<16u || edge*2u>dims.x) return p;
    uint columns = dims.x/(edge*2u);
    [loop] for (uint k=0u; k<count; ++k) {
        uint a = decal_word(atlas,dims,(entry & 0xffffffu)+k);
        uint flags = decal_word(atlas,dims,a+3u);
        if ((flags & uint(round(receiver)))==0u) continue;
        uint settings = decal_word(atlas,dims,a+11u);
        uint tag = settings & 65535u;
        float alpha = float((flags>>16u)&255u)/255.;
        if (tag!=0u) {
            // A fractional boundary can reveal the end of a trail gradually.
            alpha *= saturate(sequence.z)*saturate(1.+min(tag-sequence.x,sequence.y-tag));
            if (alpha==0.) continue;
        }
        float3 relative = world-decal_vector(atlas,dims,a);
        float3 u = decal_vector(atlas,dims,a+4u);
        float3 v = decal_vector(atlas,dims,a+8u);
        float2 uv = 0.5+float2(dot(relative,u),dot(relative,v));
        if (!(all(uv>0.) && all(uv<1.))) continue;
        float3 t = unit_or(u,float3(1.,0.,0.));
        float3 b = unit_or(v,float3(0.,0.,-1.));
        float3 normal = cross(t,b);
        float depth = asfloat(decal_word(atlas,dims,a+7u));
        float distance = abs(dot(relative,normal));
        float incidence = dot(geometric,normal);
        if (!(distance<depth && incidence>0.32)) continue;
        alpha *= (1.-smoothstep(.72,1.,distance/depth))*smoothstep(.32,.64,incidence);

        // Explicit gradients are valid inside a divergent loop. Trilinear
        // sampling stays at least half a texel inside BOTH selected mips.
        float2 gx = float2(dot(dx,u),dot(dx,v));
        float2 gy = float2(dot(dy,u),dot(dy,v));
        float footprint = max(dot(gx,gx),dot(gy,gy));
        alpha *= 1.-smoothstep(.04,.36,footprint);
        if (!(alpha>0.)) continue;
        float lod = clamp(.5*log2(max(1.,footprint*edge*edge)),0.,log2(float(edge))-2.);
        float safe = .5*exp2(ceil(lod))/edge;
        float2 border = min(uv,1.-uv);
        alpha *= smoothstep(0.,safe,min(border.x,border.y));
        uint tile = (flags>>8u)&255u;
        uint2 start = uint2(2u*(tile%columns)*edge,(shape>>16u)+(tile/columns)*edge);
        float2 texel = float2(start)+clamp(uv,safe,1.-safe)*edge;
        float4 ink = atlas.SampleLevel(filtering,texel/dims,lod);
        alpha *= ink.a;
        if (!(alpha>0.)) continue;
        float4 detail = atlas.SampleLevel(filtering,(texel+float2(edge,0.))/dims,lod);

        // Rotate the projected slope into the receiver tangent plane.
        // Only the shading normal changes. Shadow bias uses the original plane.
        float3 substrate = unit_or(lerp(geometric,p.n,float(flags>>24u)/255.),geometric);
#ifndef SASHIKO_DIAG_NO_NORMAL
        float2 slope = (detail.rg*255.-128.)/127.;
        float3 tilt = t*slope.x + b*slope.y;
        tilt -= geometric*dot(geometric,tilt);
        substrate = unit_or(substrate*sqrt(max(.01,1.-dot(slope,slope)))+tilt,geometric);
#endif
        float stain = float((settings>>16u)&255u)/255.;
        float3 albedo = ink.rgb*ink.rgb*lerp(1.,p.diffuse,stain);
        MaterialClosure top = p;
        top.n = substrate;
        top.diffuse = albedo*(1.-detail.a);
        top.f0 = lerp(float(settings>>24u)/255.,albedo,detail.a);
        top.f90 = 1.;
        top.rough = detail.b;
        top.diffuse_rough = detail.b;
        top.emission = 0.;
        p = interpolate_closure(p,top,alpha);
    }
    return p;
}
#endif
