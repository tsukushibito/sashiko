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
MineralPlane mineral_plane(float2 p,float2 dx,float2 dy,float width,
        Texture2D<float4> color,SamplerState cs,uint ct,
        Texture2D<float4> relief,SamplerState rs,uint rt,
        Texture2D<float4> weather,SamplerState ws,uint wt) {
    UvGradient g = {p,dx*width,dy*width};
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

MaterialClosure mineral_surface(MaterialClosure bed,MaterialFrame f,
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
    // Clamp smooth-normal projection to the actual face near a sharp
    // lip, so a chart viewed edge-on never paints a long smear.
    float3 face=abs(unit_or(cross(world_dx,world_dy),f.n));
    float3 axis=lerp(abs(f.n),face,saturate(1.6-1.55*dot(face,abs(f.n))));
    float3 w=axis*axis;
    w=w*w*w;
    w/=max(dot(w,1.0.xxx),.00001);
    // At grazing incidence an isotropic mip chosen by the long axis
    // erases cross-slope grain. Limit the correction to one mip and only
    // apply it to fine detail. A side-on projection alone is insufficient.
    float3 area=cross(dx,dy);
    float span=max(dot(dx,dx),dot(dy,dy));
    float width=.5+.5*smoothstep(.025,.42,dot(area,area)/max(span*span,1.e-20));
    MineralPlane x=mineral_plane(p.zy,dx.zy,dy.zy,width,color,cs,ct,relief,rs,rt,weather,ws,wt);
    MineralPlane y=mineral_plane(p.xz,dx.xz,dy.xz,width,color,cs,ct,relief,rs,rt,weather,ws,wt);
    MineralPlane z=mineral_plane(p.xy,dx.xy,dy.xy,width,color,cs,ct,relief,rs,rt,weather,ws,wt);
    float4 albedo=x.albedo*w.x+y.albedo*w.y+z.albedo*w.z;
    float4 masks=x.weather*w.x+y.weather*w.y+z.weather*w.z;
    float2 cavity=x.relief.zw*w.x+y.relief.zw*w.y+z.relief.zw*w.z;
    MaterialClosure rock=material_base(f,float3(0.,0.,1.),1.,0.,.7,1.52,1.,1.,cavity.y,0.,0u,.7);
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
    // Runoff follows gravity across chart boundaries. Sample a column at
    // the same horizontal coordinate on neighbouring blocks, with only a
    // small lateral drift as height changes. The broad mask breaks the flow.
    float2 streak=float2(.0088,-.0055);
    UvGradient column = {
        world.xz*.173 + .057*p.xz + streak*world.y,
        world_dx.xz*.173 + .057*dx.xz + streak*world_dx.y,
        world_dy.xz*.173 + .057*dy.xz + streak*world_dy.y
    };
    float4 runoff=material_texel(weather,ws,wt,column);
    // Strong streaks are confined to patches of the cliff. A second
    // projection at an unrelated scale also breaks distant repetition.
    float3 macro=float3(.047,.024,.041);
    UvGradient drift = {
        (macro*world).xz+(macro*world).yy*float2(.57,-.43)+.052*bend.xy,
        (macro*world_dx).xz+(macro*world_dx).yy*float2(.57,-.43)+.052*(slope*mineral_direction(world_dx)).xy/.31,
        (macro*world_dy).xz+(macro*world_dy).yy*float2(.57,-.43)+.052*(slope*mineral_direction(world_dy)).xy/.31
    };
    float4 crust=material_texel(weather,ws,wt,drift);
    float wall=1.-smoothstep(.42,.91,abs(f.n.y));
    // A pore band can carry a narrow drip for several metres. Keep the
    // dark oxide in the sheltered channel. Fresh, high chips interrupt it.
    float traces=runoff.g+.36*runoff.r+.31*(runoff.a-.3)+.11*(1.-cavity.x);
    float tracks=smoothstep(.35,.78,traces+.11*masks.g);
    float oxide=smoothstep(.61,.94,traces+.24*masks.r-.24*masks.g);
    // Wide fans follow joints and split into narrow tracks at a lip.
    // Unweathered patches under a recent flake shed water more readily.
    float retained=saturate(.68*crust.g+.41*crust.r+.39*masks.g+.24*damp-.13*cavity.x);
    float bleached=smoothstep(.39,.79,cavity.x+.15*bend.z-.38*retained);
    // Water follows breaks in the crust. Keep large areas of the face
    // untouched even when a nearby joint is heavily stained.
    float source=smoothstep(.04,.61,.72*crust.g+.23*masks.r+.31*damp+.11*(1.-cavity.x));
    float wash=wall*saturate((.47+.45*age)*tracks*(.11+.90*retained)+.19*oxide)*(.49+.51*source);
    // Water wicks up from saturated ground even after a dry spell. Keep
    // the tide mark broken by the same pores and veins that collect rain.
    float wick=smoothstep(.23,.71,damp+.14*retained+.12*masks.a-.10*bleached);
    float wet=saturate(film*(.32+.66*masks.a+.47*retained+.27*wash-.16*bleached)+wick);
    float ledge=saturate(f.n.y+.15);
    float colony=saturate(.68*masks.b+.37*crust.b+.22*runoff.b+.27*retained-.14*bleached);
    float moss=smoothstep(.37,.74,colony+.16*masks.g-.12*cavity.x);
    float lichen=saturate((.37*colony+.69*moss)*(.42+age+1.03*damp)*(.45+.62*ledge+.55*wash));
    float sediment=saturate(ledge*age*(.73*masks.g+.31*crust.g));
    float etch=saturate(.57*masks.r+.44*masks.g+.62*masks.a-.37*cavity.x);
    float3 stone=albedo.rgb*lerp(1.04,.78,age)*(.94+.05*bend.y-.04*bend.x-.39*crust.r+.12*crust.g+.29*bleached);
    stone*=1.08-.34*etch;
    stone=lerp(stone,float3(.156,.100,.066),masks.r*age*.48);
    stone*=lerp(1.0.xxx,float3(.29,.30,.38),wash);
    stone*=lerp(1.0.xxx,float3(.81,.70,.67),oxide*wall*source);
    stone=lerp(stone,float3(.117,.103,.082),sediment*.68);
    stone=lerp(stone,lerp(float3(.134,.152,.103),float3(.026,.041,.013),saturate(retained+damp)),lichen);
    float cover=saturate(site.x-1.);
    float breakUp=.77*(masks.g-.3)+.42*(cavity.x-.48)+.48*(crust.g-.32);
    float coat=smoothstep(.05,.97,cover+breakUp*cover*(1.-cover)*3.5);
    rock.diffuse=stone*lerp(1.,.48,wet)*lerp(1.,.71,wick);
    rock.rough=lerp(saturate(albedo.a+.12*lichen),.21+.25*lichen+.14*albedo.a-.067*wash,wet);
    rock.diffuse_rough=rock.rough;
    // At a buried rim the neighbouring terrain evaluates these same
    // samples with the same grain chart, including the gravel normal.
    bed.diffuse*=lerp(1.0.xxx,float3(.46,.54,.63),film);
    bed.rough=lerp(bed.rough,.33,film);
    bed.diffuse_rough=bed.rough;
    return interpolate_closure(rock,bed,coat);
}
#endif
