#ifndef SASHIKO_TRIPLANAR
#define SASHIKO_TRIPLANAR 1

// All three charts are defined in metres. Project a surface gradient instead
// of averaging tangent normals from unrelated frames. The same gradient is
// valid for either sign of a face and for non-uniformly scaled instances.
struct MineralPlane {
    float4 albedo;
    float4 relief;
    float4 weather;
};
MineralPlane mineral_plane(float2 p,float2 dx,float2 dy,
        Texture2D<float4> color,SamplerState cs,uint ct,
        Texture2D<float4> relief,SamplerState rs,uint rt,
        Texture2D<float4> weather,SamplerState ws,uint wt) {
    UvGradient g = {p,dx,dy};
    MineralPlane a;
    a.albedo=material_texel(color,cs,ct,g);
    a.relief=material_texel(relief,rs,rt,g);
    // Staining has a larger physical scale than individual quartz grains.
    UvGradient broad = {p*.283,dx*.283,dy*.283};
    a.weather=material_texel(weather,ws,wt,broad);
    return a;
}

// A slow, continuous perturbation breaks repetitions across neighbouring
// outcrops. Its Jacobian also transforms mip gradients and the normal below.
float3 mineral_direction(float3 v) {
    return .48*v + .39*v.yzx - .51*v.zxy;
}

MaterialClosure mineral_surface(MaterialClosure rock,MaterialFrame f,
        float3 world,float3 world_dx,float3 world_dy,float2 site,float rate,float film,
        Texture2D<float4> color,SamplerState cs,uint ct,
        Texture2D<float4> relief,SamplerState rs,uint rt,
        Texture2D<float4> weather,SamplerState ws,uint wt) {
    float3 bend,slope;
    sincos(mineral_direction(world),bend,slope);
    slope*=.31;
    float3 p=(world+.31*bend)*rate;
    float3 dx=(world_dx+slope*mineral_direction(world_dx))*rate;
    float3 dy=(world_dy+slope*mineral_direction(world_dy))*rate;
    float3 w=f.n*f.n;
    w=w*w*w;
    w/=max(dot(w,1.0.xxx),.00001);
    MineralPlane x=mineral_plane(p.zy,dx.zy,dy.zy,color,cs,ct,relief,rs,rt,weather,ws,wt);
    MineralPlane y=mineral_plane(p.xz,dx.xz,dy.xz,color,cs,ct,relief,rs,rt,weather,ws,wt);
    MineralPlane z=mineral_plane(p.xy,dx.xy,dy.xy,color,cs,ct,relief,rs,rt,weather,ws,wt);
    float4 albedo=x.albedo*w.x+y.albedo*w.y+z.albedo*w.z;
    float4 masks=x.weather*w.x+y.weather*w.y+z.weather*w.z;
    float2 cavity=x.relief.zw*w.x+y.relief.zw*w.y+z.relief.zw*w.z;
#ifndef SASHIKO_DIAG_NO_NORMAL
    float3 gradient=0.;
    gradient.zy+=(x.relief.xy*2.-1.)*w.x;
    gradient.xz+=(y.relief.xy*2.-1.)*w.y;
    gradient.xy+=(z.relief.xy*2.-1.)*w.z;
    float3 dg=slope*gradient;
    gradient+=.48*dg+.39*dg.zxy-.51*dg.yzx;
    rock.n=unit_or(f.n+gradient-f.n*dot(gradient,f.n),f.n);
#endif
    float age=saturate(site.x), damp=saturate(site.y);
    float wet=saturate(film*(.57+.64*masks.a+.36*(1.-cavity.x))+.28*damp);
    float ledge=saturate(f.n.y+.15);
    float lichen=saturate(masks.b*(.44+age+.48*damp)*(.5+.5*ledge));
    float sediment=saturate(ledge*age*masks.g);
    float3 stone=albedo.rgb*lerp(.82,1.16,age)*(.99+.093*bend.y-.064*bend.x);
    stone=lerp(stone,float3(.19,.124,.070),masks.r*age*.62);
    stone=lerp(stone,float3(.145,.117,.073),sediment*.58);
    stone=lerp(stone,float3(.115,.142,.062),lichen*.81);
    rock.diffuse*=stone*lerp(1.,.48,wet);
    rock.rough=lerp(saturate(albedo.a+.12*lichen),.24,wet);
    rock.diffuse_rough=rock.rough;
    rock.ao*=cavity.y;
    return rock;
}
#endif
