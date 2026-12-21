// One botanical instance occupies the same six rows as a PBR transform.
// The only mesh input is a parameter grid. Program and descriptor sizes stay
// fixed, including on the last partially filled page.
#include "meadow_collar.hlsli"
struct BladeVertex { float3 position; float3 normal; float4 tangent; float2 uv; uint mask; };
float3 grass_unit(float3 v) { return v*rsqrt(max(dot(v,v),1.e-20)); }
// Canonical fan of rooted, tapered blades. Integer arithmetic keeps the
// reconstructed and instanced local coordinates bit-identical (tuft.rs).
float3 tuft_point(uint blade, uint corner, uint count) {
    uint seed = (blade + 17u) * 2654435769u;
    seed = (seed ^ (seed >> 16)) * 2246822519u;
    int across = int((seed >> 16) & 127u) - 63;
    int along = int((seed >> 23) & 127u) - 63;
    int x = 128 + int((blade * 477u + 113u) % 768u);
    int z = int((blade * 283u + 417u) % 704u) - 352;
    int tip = 800 + int(seed & 223u);
    int h = corner == 4u ? tip : (corner >= 2u ? tip / 2 : 0);
    int side = corner == 4u ? 0 : ((corner & 1u) == 0u ? -1 : 1);
    int width = count == 16u ? 72 : 100;
    int bend = corner == 4u ? 3 : (corner >= 2u ? 1 : 0);
    x += across * bend + side * width;
    z += along * bend + side * (int((seed >> 8) & 127u) - 63);
    return float3(clamp(x,0,1024), h, z) * (1./1024.);
}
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
        float3 local=grid;
        // Uniform per draw. Negative heights encode a procedural template.
        [branch] if (grid.y<0.) local=tuft_point(uint(grid.x),uint(-grid.y-1.),uint(grid.z));
        float3 edge=r.xyz-p.xyz;
        float3 depth=float3(-edge.z,0.,edge.x);
        float3 bottom=lerp(p.xyz,r.xyz,local.x);
        float3 top=lerp(q.xyz,axis.xyz,local.x);
        v.position=lerp(bottom,top,local.y)+depth*local.z;
        v.uv=lerp(float2(p.w,q.w),float2(r.w,axis.w),local.xy);
        v.normal=state.xyz;
        v.tangent=float4(grass_unit(edge-v.normal*dot(v.normal,edge)),-1.);
        return v;
    }
    bool attached=meta.y>=6.;
    if(meta.y==5.) {
        SheathRing ring=sheath_ring(p.xyz,r.xyz,p.w,i,n);
        v.normal=sheath_radial(ring.dir,meta.w+grid.x*2.);
        v.position=ring.center+v.normal*ring.radius;
        v.tangent=float4(cross(v.normal,ring.dir),-1.);
        float tile=axis.w>=8. ? 8. : 0.;
        v.uv=float2((tile+.04+.92*u)/16.,.002+.996*.08*t);
        return v;
    }
    float baseV=0.;
    if(attached) {
        float diameter=length(state.yz);
        uint packed=uint(meta.y-6.);
        float index=float(packed/12u+1u);
        float sector=float(packed%12u);
        float count=axis.w>=8. ? 11.:5.;
        SheathRing ring=sheath_ring(p.xyz,axis.xyz,diameter,index,count);
        baseV=.08*index/count;
        if(i<=1.) {
            float angle=sector+2.-2.*grid.x;
            float3 radial=sheath_radial(ring.dir,angle);
            v.position=ring.center+radial*ring.radius;
            // Continue the actual polygon edge, including the rate at
            // which the tube narrows, before unfolding into a blade.
            if(i==1.) {
                SheathRing prior=sheath_ring(p.xyz,axis.xyz,diameter,index-1.,count);
                float3 edge=ring.center-prior.center+radial*ring.radius
                           -sheath_radial(prior.dir,angle)*prior.radius;
                v.position+=edge*min(.45,ring.radius*rsqrt(max(dot(edge,edge),1.e-20)));
            }
            v.normal=-radial;
            v.tangent=float4(cross(v.normal,ring.dir),-1.);
            v.uv=float2((axis.w+.04+.92*u)/16.,.002+.996*(baseV+.006*i));
            return v;
        }
        p.xyz=ring.center+sheath_radial(ring.dir,sector)*ring.radius;
        axis.xyz=float3(state.y,0.,state.z)/max(diameter,1.e-10);
        t=(i-1.)/(n-1.);
    }
    bool leaf=meta.y==1. || attached;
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
    float coord=leaf ? t*lerp(meta.z,1.,t) : t;
    if(attached) coord=lerp(baseV+.006,1.,coord);
    v.uv=float2((axis.w+.04+.92*u)/16.,.002+.996*coord);
    return v;
}
