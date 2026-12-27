// One botanical instance occupies the same six rows as a PBR transform.
// The only mesh input is a parameter grid. Program and descriptor sizes stay
// fixed, including on the last partially filled page.
#include "meadow_collar.hlsli"
struct BladeVertex { float3 position; float3 normal; float4 tangent; float2 uv; uint mask; };
float3 grass_unit(float3 v) { return v*rsqrt(max(dot(v,v),1.e-20)); }
float ribbon_taper(float t) {
    return lerp(.68,1.,saturate(t*2.))*(1.-.975*t*t);
}
// Only fill a deficit across the projected blade. Keep the original
// longitudinal curve, shading frame and taper. The perspective Jacobian
// magnifies by at most focal * distance / depth^2, including at the edges.
float3 leaf_span(float3 side, float3 dir, float width, float3 ray, float depth, uint focal) {
    float3 across=grass_unit(cross(ray,dir));
    float facing=dot(across,side);
    float pixel=depth*depth*rsqrt(max(dot(ray,ray),1.e-12))/float(max(focal,1u));
    float target=min(.60*width,.5*pixel);
    float deficit=max(0.,target-abs(facing)*width);
    // Fade through the edge-on singularity instead of flipping both
    // edges and their texture coordinates in a single frame.
    float signWeight=clamp(facing*16.,-1.,1.);
    return width*side+across*(signWeight*deficit);
}
// Four independent blades share a cell-relative origin. Each has three
// quadratic controls, its own material tile, width and transverse axis.
// A zero width marks padding. All loads stay inside this 96-byte record.
BladeVertex distant_leaf(uint address, float3 grid, CameraData camera) {
    uint slot=min(uint(-grid.z-1.),3u);
    uint4 header=transform_table.Load4(address);
    uint4 packed=transform_table.Load4(address+16u+slot*16u);
    uint tail=transform_table.Load(address+80u+slot*4u);
    float4 a=f16tof32(packed);
    float4 b=f16tof32(packed>>16);
    float3 p=float3(a.x,a.w,b.x);
    float3 q=float3(a.y,b.w,b.y);
    float3 r=float3(a.z,f16tof32(tail),b.z);
    // meadow.comp encodes a straight supporting stem in place of q.xz.
    // Keep its tip thick enough to meet the attached flower head.
    bool culm=packed.y==0x7bff7bffu;
    if(culm) q.xz=(p.xz+r.xz)*.5;
    uint tile=(tail>>23)&15u;
    float code=float((tail>>16)&63u);
    float width=.001*(code<=32. ? code : (code<=48. ? 2.*code-32. : 64.+(code-48.)*(190./15.)));
    float sn,cs;
    sincos(float(tail>>27)*0.19634954,sn,cs);
    float t=grid.y;
    // The two inner rings of L3 converge on the single L4 midpoint.
    // Incoming L3, forced plots, and the last fade never exceed 30.
    uint profile=(header.w>>25u)&63u;
    float collapse=saturate((float(profile)-30.)/30.);
    t=lerp(t,round(t*2.)*.5,collapse);
    float3 dir=grass_unit(lerp(q-p,r-q,t));
    float3 normal=grass_unit(cross(dir,float3(cs,0.,sn)));
    float3 side=cross(normal,dir);
    float3 center=lerp(lerp(p,q,t),lerp(q,r,t),t);
    float taper=culm ? 1.-.18*t : ribbon_taper(t);
    center+=asfloat(header.xyz);
    float3 span=side*(width*taper);
    uint focal=((header.w>>9u)&15u)*256u;
    if((tail&(1u<<22))!=0u && focal!=0u) {
        float3 ray=center-camera.eye.xyz;
        float depth=dot(ray,camera.camera_forward_blend.xyz);
        span=leaf_span(side,dir,width*taper,ray,depth,focal);
    }
    BladeVertex v;
    v.position=center+span*(grid.x-.5);
    v.normal=normal;
    v.tangent=float4(side,-1.);
    v.uv=float2((float(tile)+.04+.92*grid.x)/16.,.002+.996*t);
    uint wet=(header.w>>(tile>=8u ? 18u:13u))&31u;
    uint shade=((header.w>>23u)&3u)|((header.w>>31u)<<2u);
    // LOD 3/4 contain only leaf ribbons and intact culm/plume pairs.
    // A plume clears the canopy. Half the ground value approximates
    // the exposed end of the remaining leaf ribbons after filtering.
    bool plume=!culm && (tail&(1u<<22u))==0u;
    uint low=plume ? 0u:shade;
    uint high=low/2u;
    v.mask=(header.w&511u)|(((wet<<3u)|(wet>>2u))<<9u)|(min(30u,profile)<<18u)
          |(low<<23u)|(high<<26u)|(1u<<29u)|(uint(plume)<<30u);
    return v;
}
// A shoot instance spans paired, tapered ribbons and one supporting
// axis. Only the width vector faces the eye. Growth, bend, age and the
// diffuse normal are fixed in the tree's frame, including in backlight.
BladeVertex pine_vertex(uint address,float3 grid,CameraData camera) {
    float4 p=asfloat(transform_table.Load4(address));
    float4 q=asfloat(transform_table.Load4(address+16u));
    float4 right=asfloat(transform_table.Load4(address+32u));
    float4 axis=asfloat(transform_table.Load4(address+48u));
    float4 up=asfloat(transform_table.Load4(address+64u));
    float4 state=asfloat(transform_table.Load4(address+80u));
    float k=grid.z-16., pair=floor(k*.5), t=grid.y;
    float side=frac(k*.5)*4.-1.;
    uint bits=uint(up.w);
    float capacity=float(bits&255u);
    bool twig=pair>=capacity;
    bool bud=twig && side>0.;
    BladeVertex v=(BladeVertex)0;
    v.mask=(1u<<30u)|((bits>>8u)&255u)|((bits>>16u)<<9u);
    v.position=p.xyz;
    if(pair>=q.w && !twig) return v;

    // Mirror the master's basal old needles, shared sheath, phyllotaxis
    // and paired divergence. Keep the first pairs dispersed along the stem.
    float3 h=frac((pair+1.)*float3(.754878,.56984,.438579)+axis.w*float3(31.,43.,71.));
    float3 rnd=frac(h.yzx*float3(43.51,35.31,23.77)+h.zxy*17.33);
    float z=.08+.89*pow(max(.0001,h.x),.75);
    bool old=z<.34 && rnd.z<saturate(state.x/.195);
    float sn,cs;
    sincos(pair*2.39996+axis.w*6.283185+h.y*.21,sn,cs);
    // The master turns up at 51% of the stem. Follow the same polyline
    // for both the attachment and its support. The one-span grids keep
    // a straight support, so a reduced twig cannot leave needles floating.
    float rise=capacity>32. ? .205*length(q.xyz) : 0.;
    float3 origin=p.xyz+q.xyz*z-up.xyz*(rise*min(z,1.-z));
    float3 growth=grass_unit(q.xyz+up.xyz*(rise*(2.*z-1.)));
    float3 radial=cs*right.xyz+sn*cross(growth,right.xyz);
    float3 tangent=grass_unit(cross(growth,radial));
    float angle=1.26-.60*z+.39*(h.z*2.-1.)+(old?.37:0.);
    sincos(angle,sn,cs);
    float3 forward=growth*cs+radial*sn;
    float3 dir=grass_unit(forward+tangent*(side*(.015+.124*rnd.x*rnd.x)));
    float3 bend=-up.xyz*(.08+.23*rnd.y)+tangent*(.18*(rnd.z*2.-1.));
    float len=p.w*clamp((.90+.28*frac(h.y*17.+side*.11))*(1.-.35*pow(z,9.)),state.z,state.w);
    float taper=1.-.92*t*t*t;
    if(capacity>56.) {
        // Use the four nonuniform rings and pointed tip of shoot::needle.
        // The integral of their linearly interpolated radii is .8264.
        taper=t==0. ? .78:t==.25 ? 1.:t==.5 ? .91:t==.75 ? .58:0.;
        t=t==0. ? 0.:t==.25 ? .32:t==.5 ? .66:t==.75 ? .92:1.;
    }
    float3 pos=origin+radial*(.0014*(p.w/.096))+len*t*(dir+bend*t);
    float3 along=grass_unit(dir+bend*(2.*t));
    // Trapezoidal integrals of the taper sampled at 4/2/1 segments.
    float width=right.w*taper/(capacity>56. ? .8264 : capacity>32. ? .7125 : .54);
    if(twig) {
        if(capacity>56.) t=grid.y;
        pos=p.xyz+q.xyz*t-up.xyz*(rise*min(t,1.-t));
        along=axis.xyz;
        width=(.0068-.0022*t)*(p.w/.096);
        if(bud) {
            // The terminal scale closes the cut stem. Its length follows
            // the shoot, independent of the authored needle length.
            along=grass_unit(axis.xyz+.21*up.xyz);
            pos=p.xyz+q.xyz+along*(t*.105*length(q.xyz));
            width=(.0053-.0051*t*t)*(p.w/.096);
        }
    }
    float3 normal=grass_unit(axis.xyz*.28+radial*.64+float3(0,.87,0));
    if(capacity>56.) {
        // Match the master's triangular section (perimeter 4.864 radii).
        // The first and last lanes coincide, closing the seam.
        float turn=side*(rnd.x-.5)*3.06*t;
        float3 a=grass_unit(cross(along,twig?right.xyz:tangent));
        float3 b=cross(a,along);
        sincos(turn,sn,cs);
        float2 xy=grid.x==1.?float2(0,.87):float2(grid.x==2.?-.92:.92,-.33);
        float3 shell=(a*cs+b*sn)*xy.x+(b*cs-a*sn)*xy.y;
        v.position=pos+shell*(width*.646);
        normal=grass_unit(normal*.65+shell);
    } else {
        float3 edge=grass_unit(cross(camera.eye.xyz-pos,along));
        v.position=pos+(grid.x-.5)*width*edge;
    }
    v.normal=normal;
    v.tangent=float4(grass_unit(cross(normal,along)),-1.);
    float age=old?.86+.11*rnd.x:clamp(state.y+.32*(rnd.x-.5)+.37*(z-.59),.1,.76);
    v.uv=float2(t,bud?-2.:twig?-1.:age);
    return v;
}
BladeVertex blade_vertex(uint address,float3 grid,CameraData camera) {
    [branch] if(grid.z>=16.) return pine_vertex(address,grid,camera);
    [branch] if(grid.z<0.) return distant_leaf(address,grid,camera);
    float4 p=asfloat(transform_table.Load4(address));
    float4 q=asfloat(transform_table.Load4(address+16));
    float4 r=asfloat(transform_table.Load4(address+32));
    float4 axis=asfloat(transform_table.Load4(address+48));
    float4 meta=asfloat(transform_table.Load4(address+64));
    float4 state=asfloat(transform_table.Load4(address+80));
    // The upper bytes of the exact integer carry wind for the camera.
    // Depth, shadow and forward rendering all use the same low byte.
    meta.y=float(uint(meta.y)&255u);
    uint rings=uint(meta.x);
    float n=max(float(rings&31u),1.);
    float i=min(n,grid.y);
    float u=grid.x/max(grid.z,1.);
    float t=i/n;
    BladeVertex v;
    v.mask=asuint(state.w)|(uint(meta.y==3.)<<30u);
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
    float collapse=float(rings>>9u)/255.;
    float coarse=max(float((rings>>5u)&15u),1.);
    // Collapse the redundant samples, not just the centre line. All
    // attributes (including damaged edges) meet at the target ring. Keep
    // both support rings of attached blades fixed to the sheath.
    float target=round(t*coarse);
    float u2=target/coarse;
    if(leaf && n>=4.) t+=.055*sin(t*6.28318531);
    if(leaf && coarse>=4.) u2+=.055*sin(u2*6.28318531);
    t=lerp(t,u2,collapse);
    float3 dir=grass_unit(lerp(q.xyz-p.xyz,r.xyz-q.xyz,t));
    float3 face=grass_unit(cross(dir,axis.xyz));
    float sn,cs;
    sincos(t*r.w,sn,cs);
    float3 across=cross(face,dir)*cs+face*sn;
    float3 up=cross(dir,across);
    float3 center=lerp(lerp(p.xyz,q.xyz,t),lerp(q.xyz,r.xyz,t),t);
    float taper=stem ? 1.-.2*t : (leaf ? (.58+.42*saturate(t*5.))*(1.-.985*pow(t,2.25)) : 1.-.79*t);
    float x=u*2.-1.;
    float ribbon=meta.y==1. ? state.y:0.;
    taper=lerp(taper,ribbon_taper(t),ribbon);
    float ridge=leaf && axis.w>=8. ? .108*(1.-ribbon):0.;
    float steep=2.*x*q.w-(abs(x)<.27 ? ridge*3.6*sign(x):0.);
    float relief=q.w*x*x+ridge*max(0.,1.-abs(x)*4.);
    // Quantized damage stream is fixed to this organ and longitudinal ring.
    uint h=uint(state.x)^uint(i)*2654435769u;
    h=(h^(h>>16))*0x7feb352du;
    uint h2=uint(state.x)^uint(target)*2654435769u;
    h2=(h2^(h2>>16))*0x7feb352du;
    float ragged=abs(x)>.9 && t>.61 ? meta.w*lerp(float(h>>8),float(h2>>8),collapse)/16777216.:0.;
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
