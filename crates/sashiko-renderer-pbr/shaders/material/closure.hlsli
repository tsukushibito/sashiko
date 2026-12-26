// Shared by the offline material compiler's fragment and compute projections.
// All texture accesses use explicit gradients in the caller.
#ifndef SASHIKO_CLOSURE
#define SASHIKO_CLOSURE
#include "sampling.hlsli"

#ifndef BISTRO_MATERIAL_SHADOW
float3 decode_material_normal(float3 texel, float scale, uint encoding) {
#ifdef SASHIKO_DIAG_NO_NORMAL
    return float3(0.,0.,1.);
#else
    return unit_or(unpack_normal(texel, scale, encoding), float3(0.,0.,1.));
#endif
}
float3 orient_normal(float3 n, float4 rows) {
    return float3(dot(rows.xy,n.xy), dot(rows.zw,n.xy), n.z);
}
float3 detail_normal(float3 n, float3 fine, float weight) {
    float3 d=lerp(float3(0.,0.,1.),fine,weight);
    return unit_or(float3(n.xy+d.xy,n.z*d.z),n);
}

// Projection of a response for lightmaps, probes, screen-space effects and
// auxiliary surfaces. Direct light retains the full expression.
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

float3 material_response(MaterialClosure p, float3 v, float3 l, float3 h, float vh) {
    float nl=saturate(dot(p.n,l)), nv=saturate(dot(p.n,v)), nh=saturate(dot(p.n,h));
    return nl * evaluate_brdf(nl, nv, nh, vh, p.f0, p.f90, p.diffuse, p.rough, p.model, p.diffuse_rough);
}
float coat_transmission(float nl, float nv, float w) {
    return lerp(1., (1.-coat_fresnel(nl)) * (1.-coat_fresnel(nv)), w);
}
float3 coat_response(float3 base, float3 n, float w, float r,
                     float3 v, float3 l, float3 h, float vh) {
    float nl=saturate(dot(n,l)), nv=saturate(dot(n,v)), nh=saturate(dot(n,h));
    return base * coat_transmission(nl,nv,w) + nl*w*ggx_specular(nl,nv,nh,r,coat_fresnel(vh));
}
float sheen_transmission(float nl, float nv, float3 tint) {
    float grazing=1.-min(nl,nv);
    return 1.-max_channel(tint)*(0.25+0.75*grazing*grazing);
}
float sheen_brdf(float nl, float nv, float nh, float r) {
    float inv=rcp(max(r*r,0.001));
    float charlie=(2.+inv)*pow(saturate(1.-nh*nh),0.5*inv)/(2.*PI);
    return charlie * (0.25/max(1.e-6,nl+nv-nl*nv));
}
float3 sheen_response(float3 base, float3 n, float3 tint, float r,
                      float3 v, float3 l, float3 h) {
    float nl=saturate(dot(n,l)), nv=saturate(dot(n,v)), nh=saturate(dot(n,h));
    return base * sheen_transmission(nl,nv,tint) + tint*(nl*sheen_brdf(nl,nv,nh,r));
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
