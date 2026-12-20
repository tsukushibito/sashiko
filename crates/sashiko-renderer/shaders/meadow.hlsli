// One botanical instance occupies the same six rows as a PBR transform.
// The only mesh input is a parameter grid. Program and descriptor sizes stay
// fixed, including on the last partially filled page.
struct BladeVertex { float3 position; float3 normal; float4 tangent; float2 uv; uint mask; };
float3 grass_unit(float3 v) { return v*rsqrt(max(dot(v,v),1.e-20)); }
BladeVertex blade_vertex(uint address,float3 grid) {
    float4 p=asfloat(transform_table.Load4(address));
    float4 q=asfloat(transform_table.Load4(address+16));
    float4 r=asfloat(transform_table.Load4(address+32));
    float4 axis=asfloat(transform_table.Load4(address+48));
    float4 meta=asfloat(transform_table.Load4(address+64));
    float4 state=asfloat(transform_table.Load4(address+80));
    float n=max(meta.x,1.);
    float i=min(n,grid.y);
    float u=grid.x/max(grid.z,1.);
    float t=i/n;
    BladeVertex v;
    v.mask=uint(state.w);
    if (meta.y==4.) {
        v.position=lerp(lerp(p.xyz,q.xyz,t),lerp(r.xyz,axis.xyz,t),u);
        v.uv=lerp(float2(p.w,q.w),float2(r.w,axis.w),float2(u,t));
        v.normal=state.xyz;
        v.tangent=float4(grass_unit((r.xyz-p.xyz)-v.normal*dot(v.normal,r.xyz-p.xyz)),-1.);
        return v;
    }
    bool leaf=meta.y==1.;
    bool stem=meta.y==0. || meta.y==2.;
    if(leaf && n>=4.) t+=.055*sin(t*6.28318531);
    float3 dir=grass_unit(lerp(q.xyz-p.xyz,r.xyz-q.xyz,t));
    float3 face=grass_unit(cross(dir,axis.xyz));
    float sn,cs;
    sincos(t*r.w,sn,cs);
    float3 across=cross(face,dir)*cs+face*sn;
    float3 up=cross(dir,across);
    float3 center=lerp(lerp(p.xyz,q.xyz,t),lerp(q.xyz,r.xyz,t),t);
    float taper=stem ? 1.-.2*t : (leaf ? (.58+.42*saturate(t*5.))*(1.-.985*pow(t,2.25)) : 1.-.79*t);
    float x=u*2.-1.;
    float ridge=leaf && axis.w>=8. ? .108:0.;
    float steep=2.*x*q.w-(abs(x)<.27 ? ridge*3.6*sign(x):0.);
    float relief=q.w*x*x+ridge*max(0.,1.-abs(x)*4.);
    // Quantized damage stream is fixed to this organ and longitudinal ring.
    uint h=uint(state.x)^uint(i)*2654435769u;
    h=(h^(h>>16))*0x7feb352du;
    float ragged=abs(x)>.9 && t>.61 ? meta.w*float(h>>8)/16777216.:0.;
    float3 offset=across*x*(1.-ragged)+up*relief;
    float3 tangent=across+up*steep;
    v.normal=grass_unit(up-across*steep);
    if(stem) {
        sincos(u*6.28318531,sn,cs);
        offset=up*cs+across*sn;
        v.normal=offset;
        tangent=across*cs-up*sn;
    }
    v.position=center+offset*(.5*p.w*taper);
    v.tangent=float4(grass_unit(tangent-v.normal*dot(v.normal,tangent)),-1.);
    v.uv=float2((axis.w+.04+.92*u)/16.,.002+.996*(leaf ? t*lerp(meta.z,1.,t):t));
    return v;
}
