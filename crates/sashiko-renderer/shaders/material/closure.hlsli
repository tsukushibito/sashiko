// Shared by the offline material compiler's fragment and compute projections.
// All texture accesses use explicit gradients in the caller.
#ifndef SASHIKO_CLOSURE
#define SASHIKO_CLOSURE
#include "virtual_texture.hlsli"
#include "raster_abi.hlsli"

struct UvGradient { float2 uv; float2 dx; float2 dy; };
UvGradient transform_uv(UvGradient g, float3 u, float3 v) {
    UvGradient r;
    r.uv = float2(dot(g.uv,u.xy)+u.z, dot(g.uv,v.xy)+v.z);
    r.dx = float2(dot(g.dx,u.xy), dot(g.dx,v.xy));
    r.dy = float2(dot(g.dy,u.xy), dot(g.dy,v.xy));
    return r;
}
#ifndef BISTRO_MATERIAL_SHADOW
#include "pbr_math.hlsli"
#include "surface.hlsli"
#include "direction_scale.hlsli"

struct MaterialSample { Surface surface; float output_alpha; };
struct MaterialFrame { float3 t; float3 b; float3 n; };
MaterialFrame material_frame(float3 normal, float4 tangent, bool front) {
    float3 n = unit_or(scale_extreme_direction(normal),float3(0.,0.,1.));
    float3 t = scale_extreme_direction(tangent.xyz);
    float3 axis = abs(n.z)<0.9 ? float3(0.,0.,1.) : float3(0.,1.,0.);
    t = unit_or(t-n*dot(n,t),unit_or(cross(axis,n),float3(1.,0.,0.)));
    MaterialFrame f;
    f.t = front ? t : -t;
    f.n = front ? n : -n;
    f.b = cross(n,f.t)*(tangent.w < 0. ? -1. : 1.);
    return f;
}
float3 material_world(MaterialFrame frame, float3 n) {
    return unit_or(frame.t*n.x+frame.b*n.y+frame.n*n.z,frame.n);
}
float3 decode_material_normal(float3 texel, float scale, uint encoding) {
    float3 n = texel*2.-1.;
    if (encoding!=0u) {
        if (encoding==2u) n.y=-n.y;
        n.z=sqrt(saturate(1.-dot(n.xy,n.xy)));
    }
    return unit_or(float3(n.xy*scale,n.z),float3(0.,0.,1.));
}
float3 detail_normal(float3 n, float3 fine, float weight) {
    float3 d=lerp(float3(0.,0.,1.),fine,weight);
    return unit_or(float3(n.xy+d.xy,n.z*d.z),n);
}

// Projection of a response for lightmaps, probes, screen-space effects and
// the deferred inspection surface. Direct light retains the full expression.
struct MaterialClosure {
    float3 n;
    float3 diffuse;
    float3 f0;
    float f90;
    float rough;
    float ao;
    float3 emission;
    uint model;
    float diffuse_rough;
};
MaterialClosure material_base(MaterialFrame frame, float3 normal, float3 color,
    float metal, float rough, float ior, float strength, float3 tint, float ao,
    float3 emission, uint model, float diffuse_rough) {
    MaterialClosure p;
    p.n = material_world(frame,normal);
    p.diffuse = color*(1.-metal);
    float reflectance=(ior-1.)/max(ior+1.,1.);
    p.f0 = lerp(min(1.,tint*(reflectance*reflectance))*strength,color,metal);
    p.f90 = lerp(strength,1.,metal);
    p.rough = rough;
    p.ao = ao;
    p.emission = emission;
    p.model = model;
    p.diffuse_rough = diffuse_rough;
    return p;
}
MaterialClosure interpolate_closure(MaterialClosure a, MaterialClosure b, float w) {
    a.n=unit_or(lerp(a.n,b.n,w),a.n);
    a.diffuse=lerp(a.diffuse,b.diffuse,w);
    a.f0=lerp(a.f0,b.f0,w);
    a.f90=lerp(a.f90,b.f90,w);
    a.rough=lerp(a.rough,b.rough,w);
    a.ao=lerp(a.ao,b.ao,w);
    a.emission=lerp(a.emission,b.emission,w);
    a.diffuse_rough=lerp(a.diffuse_rough,b.diffuse_rough,w);
    return a;
}
float max_channel(float3 x) { return max(x.x,max(x.y,x.z)); }
float coat_fresnel(float mu) { return 0.04 + 0.96*pow(1.-saturate(mu),5.); }
MaterialClosure coat_projection(MaterialClosure p, float3 n, float w, float r, float3 v) {
    p.emission *= 1.-w*coat_fresnel(dot(n,v));
    float top=w*0.04, bottom=lerp(1.,0.96*0.96,w);
    float total=top+max_channel(p.f0)*bottom;
    if(total>0.) p.rough=sqrt(lerp(p.rough*p.rough,r*r,top/total));
    p.f0=min(1.,top+bottom*p.f0);
    p.diffuse*=bottom;
    return p;
}
MaterialClosure sheen_projection(MaterialClosure p, float3 tint, float r) {
    float strength=max_channel(tint);
    p.diffuse*=1.-0.25*strength;
    p.f0=lerp(p.f0,tint,0.04*strength);
    p.rough=lerp(p.rough,r,0.25*strength);
    return p;
}

float material_ggx(float nl,float nv,float nh,float r) {
    float a=max(r*r,1.e-3);
    float a2=a*a;
    float d=nh*nh*(a2-1.)+1.;
    float visibility=0.5/max(1.e-6,nv*sqrt(a2+(1.-a2)*nl*nl)+nl*sqrt(a2+(1.-a2)*nv*nv));
    return visibility*a2/max(PI*d*d,1.e-12);
}
float3 material_response(MaterialClosure p, float3 v, float3 l, float3 h, float vh) {
    float nl=saturate(dot(p.n,l)), nv=saturate(dot(p.n,v)), nh=saturate(dot(p.n,h));
    float schlick=pow(1.-vh,5.);
    float3 f=lerp(p.f0,p.f90,schlick);
    float3 diffuse=p.model==0u ? (1.-f)*p.diffuse :
        diffuse_response(p.model,p.diffuse_rough,p.rough,p.diffuse,p.f0,nl,nv,nh,vh,schlick);
    return nl*(diffuse/PI + f*material_ggx(nl,nv,nh,p.rough));
}
float3 coat_response(float3 base, float3 n, float w, float r,
                     float3 v, float3 l, float3 h, float vh) {
    float nl=saturate(dot(n,l)), nv=saturate(dot(n,v)), nh=saturate(dot(n,h));
    float transmission=lerp(1.,(1.-coat_fresnel(nl))*(1.-coat_fresnel(nv)),w);
    return base*transmission + nl*w*coat_fresnel(vh)*material_ggx(nl,nv,nh,r);
}
float3 sheen_response(float3 base, float3 n, float3 tint, float r,
                      float3 v, float3 l, float3 h) {
    float nl=saturate(dot(n,l)), nv=saturate(dot(n,v)), nh=saturate(dot(n,h));
    float inv=rcp(max(r*r,0.001));
    float charlie=(2.+inv)*pow(saturate(1.-nh*nh),0.5*inv)/(2.*PI);
    float visibility=0.25/max(1.e-6,nl+nv-nl*nv);
    float grazing=1.-min(nl,nv);
    float transmission=1.-max_channel(tint)*(0.25+0.75*grazing*grazing);
    return base*transmission+tint*(nl*charlie*visibility);
}
Surface project_material(MaterialClosure p, float3 geometric) {
    Surface s=(Surface)0;
    s.normal=p.n;
    s.geometric_normal=geometric;
    s.base_color=p.diffuse;
    s.emissive=p.emission;
    s.roughness=p.rough;
    s.occlusion=p.ao;
    s.diffuse_model=p.model;
    s.diffuse_roughness=p.diffuse_rough;
    s.sky_visibility=1.;
    return s;
}
#endif
#endif
