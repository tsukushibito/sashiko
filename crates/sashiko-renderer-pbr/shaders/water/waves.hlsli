// Advect a non-aligned spectrum with two staggered flow phases. Reset the
// displacement before velocity gradients stretch a wave into long streaks.
float3 wave_train(float2 p,float time,float size_m) {
    float4 k=float4(10.8,19.7,36.2,72.4);
    float4 ax=float4(0.37,0.94,-0.71,0.13);
    float4 az=float4(0.929,-0.341,0.704,0.992);
    float4 q=(ax*p.x+az*p.y)*k-time*float4(6.8,11.2,16.8,24.);
    q+=sin(q.yzwx*0.49)*0.72;
    float4 s,c;
    sincos(q,s,c);
    float4 amplitude=float4(0.030,0.023,0.019,0.014)*saturate(1.6-size_m*k*0.64);
    float4 slope=amplitude*c;
    return float3(dot(ax,slope),dot(az,slope),dot(k*amplitude,s));
}
struct Ripples {
    float3 normal;
    float convergence;
    float froth;
    float roughness;
};
// Gradient points back into the liquid. The last few millimetres of a
// wetting liquid curve up toward the bed. Do not tilt the whole shallow face.
float2 edge_normal(float2 xz,float depth) {
    float2 uv=(xz-patch_time.xy)*patch_time.z+0.5;
    float border_m=min(min(uv.x,uv.y),min(1.-uv.x,1.-uv.y))/patch_time.z;
    if(depth>=0.019 || border_m<=0.015)return 0.;
    const float2 e=float2(0.0009765625,0.);
    float dx=shoreline.SampleLevel(linear_clamp,uv+e.xy,0.).y-shoreline.SampleLevel(linear_clamp,uv-e.xy,0.).y;
    float dz=shoreline.SampleLevel(linear_clamp,uv+e.yx,0.).y-shoreline.SampleLevel(linear_clamp,uv-e.yx,0.).y;
    return float2(dx,dz)*(0.19*exp(-depth*205.)*smoothstep(0.015,0.55,border_m));
}

// At an emergent solid, layer.z still measures the bed far below the
// rock. Instead intersect the two *visible* depth planes locally. The
// gradient of the signed ray gap, transformed to metres on the water
// surface, points away from the solid, towards deeper water.
float3 solid_contact(float3 gap,float2 dx,float2 dy,float2 flow,float d,float2 uv,uint2 size) {
    float det=dx.x*dy.y-dx.y*dy.x;
    if(abs(det)<1.e-12 || max(abs(gap.y),abs(gap.z))>0.10)return 0.;
    float2 grad=float2(dy.y*gap.y-dx.y*gap.z,dx.x*gap.z-dy.x*gap.y)/det;
    float slope=length(grad);
    if(slope<0.03)return 0.;
    float dist=gap.x/slope;
    // Linearised capillary rise next to a wetting wall. Filter the slope
    // over the footprint normal to the contact, conserving its integral.
    const float capillary_m=0.00272;
    float gradient=max(length(gap.yz),1.e-7);
    float pixel=gradient/slope;
    float scale=max(capillary_m,0.44*pixel);
    float weight=(1.-smoothstep(0.018,0.049,pixel))*(1.-smoothstep(0.035,0.08,gap.x));
    float2 outward=grad/slope;
    float2 tilt=0.;
    if(weight>0. && dist<6.*scale) {
        // A submerged ridge can approach the surface without piercing it.
        // Check just beyond the predicted crossing, on the solid side.
        // Suppress unrelated foreground occluders as well as false rises.
        float2 step_px=(gap.yz/gradient)*(min(24.,gap.x/gradient)+1.5);
        int3 tap=int3(coords(uv-step_px/size,size),0);
        float exposed=view_depth(water_z.Load(tap))-view_depth(bed_z.Load(tap));
        weight*=smoothstep(0.,0.55*gradient,exposed)*(1.-smoothstep(0.075,0.21,exposed));
        tilt=outward*(0.61*weight*capillary_m/scale*exp(-dist/scale));
    }
    // The same intersection gives the incident current at a near wall.
    // Keep only a narrow break at the obstacle. Long wakes are attached
    // to the solid in world space, also when it is off screen.
    float contact=smoothstep(0.08,0.76,-dot(outward,flow))*(1.-smoothstep(0.005,0.062,dist));
    return float3(tilt,contact*(1.-smoothstep(0.07,0.14,gap.x)))*(1.-smoothstep(5.,8.,d));
}

// Average the slope over several texels around a nearby crest. The
// top-down, camera-relative patch is continuous under the rocks, unlike
// neighbouring pixels on opposite sides of an opaque silhouette.
float2 stream_slope(float2 p,float2 fallback,float depth,float d) {
    float2 uv=(p-patch_time.xy)*patch_time.z+0.5;
    float support=(1.-smoothstep(5.6,7.5,d))*smoothstep(0.035,0.085,depth);
    if(support<=0.)return fallback;
    const float2 du=float2(0.00390625,0.);
    float2 a=shoreline.SampleLevel(linear_clamp,uv-du.xy,0.).xy;
    float2 b=shoreline.SampleLevel(linear_clamp,uv+du.xy,0.).xy;
    float2 c=shoreline.SampleLevel(linear_clamp,uv-du.yx,0.).xy;
    float2 e=shoreline.SampleLevel(linear_clamp,uv+du.yx,0.).xy;
    if(min(min(a.y,b.y),min(c.y,e.y))<0.999)return fallback;
    float2 slope=float2(a.x-b.x,c.x-e.x)*(0.5*patch_time.z/du.x);
    return lerp(fallback,clamp(slope,-0.48,0.48),support);
}
// Short waves from unresolved rain. One expanding packet per jittered
// world-space cell. End before the support can cross the cell boundary.
float2 capillaries(float2 p,float time,float rain,float footprint) {
    float filter=1.-smoothstep(0.004,0.019,footprint);
    if(rain<=0. || filter<=0.) return 0.;
    float2 tile=floor(p*8.);
    float3 hash=frac(float3(tile.xyx)*float3(0.1031,0.1030,0.0973));
    hash+=dot(hash,hash.yzx+33.33);
    float3 seed=frac((hash.xxy+hash.yzz)*hash.zyx);
    float cycle=time*3.7+seed.z;
    float t=frac(cycle);
    float2 jitter=frac(seed.xy+floor(cycle)*float2(0.619,0.371));
    float2 radial=frac(p*8.)-0.5-(jitter-0.5)*0.4;
    float d=length(radial);
    float k=(d-0.04-0.24*t)*36.;
    float slope=sin(k)*exp(-0.26*k*k)*saturate(t*12.)*(1.-t);
    return radial/max(d,0.001)*slope*filter*rain*0.28;
}
// Angularly distributed, domain-warped short waves. Large crests carry
// narrower capillary folds. Keep the pattern tied to the moving stream.
float3 broken_crests(float2 x,float t,float breaking) {
    // In a pool, a train of broad gravity waves can carry an unbroken
    // image of the bank. At a sill or a rock, shift the slope spectrum
    // toward short, corrugated waves without resetting their phase.
    float3 k=float3(8.73,16.1,37.3);
    float3 u=float3(0.843,-0.228,0.588);
    float3 v=float3(0.538,0.974,-0.809);
    float3 a=(u*x.x+v*x.y)*k-t*float3(2.44,4.03,6.76);
    a+=sin(a.zxy*0.186)*1.34+sin(a.yzx*0.49)*(0.42+0.48*breaking);
    float3 g=sin(a)*lerp(float3(1.22,0.87,0.38),float3(0.72,1.02,1.07),breaking);
    return float3(dot(u,g),dot(v,g),dot(g,float3(0.42,0.34,0.24)));
}

// A wide range of sizes breaks up a hydraulic jump. Make contiguous
// pockets with ragged boundaries rather than whitening the whole sill.
float pockets(float2 p) {
    float2 i=floor(p);
    float2 t=frac(p);
    t=t*t*(3.-2.*t);
    float4 u=i.x+float4(0,1,0,1);
    float4 v=i.y+float4(0,0,1,1);
    float4 x=frac(u*0.1031);
    float4 z=frac(v*0.0973);
    float4 y=frac((u+v)*0.1030);
    float4 h=x*(y+31.71)+y*(z+31.71)+z*(x+31.71);
    float4 n=frac((x+y+h+h)*(z+h));
    float2 k=lerp(n.xy,n.zw,t.y);
    return lerp(k.x,k.y,t.x);
}

// Resolved gaps between bubbles in a raft. Jitter both axes and vary
// the radius. A centre is displaced at most 0.44 cells, so the four
// surrounding lattice points cover every possible disc at this pixel.
float air_gaps(float2 p) {
    float2 cell=floor(p);
    float4 x=float4(0.,1.,0.,1.);
    float4 y=float4(0.,0.,1.,1.);
    float4 u=frac((cell.x+x)*0.1031);
    float4 v=frac((cell.y+y)*0.0973);
    float4 z=frac((cell.x+cell.y+x+y)*0.1137);
    float4 h=u*(v+33.33)+v*(z+33.33)+z*(u+33.33);
    u+=h;
    v+=h;
    z+=h;
    float4 dx=frac(p.x)-x-0.88*(frac((u+v)*z)-0.5);
    float4 dy=frac(p.y)-y-0.88*(frac((u+z)*v)-0.5);
    float4 radius=0.14+0.27*frac((v+z)*u);
    float4 q=(dx*dx+dy*dy)/(radius*radius);
    float2 nearest=min(q.xy,q.zw);
    return 1.-smoothstep(0.36,1.44,min(nearest.x,nearest.y));
}

// Project sunlight back from the refracted bed sample to the surface.
// Two moving wave families fold the sun bundle into curved caustic lines.
// Average unresolved lines to neutral instead of brightening the bed.
float bed_focus(float2 x,float2 velocity,float depth,float footprint) {
    float t=patch_time.w;
    float2 q=x*float2(29.3,25.7);
    float2 drift=velocity*float2(0.68,0.75);
    q+=sin(q.yx*0.47-float2(1.82,2.16)*t)*1.42;
    float2 p=q+float2(0.43,-0.35)*q.yx;
    float2 fine=sin(p.yx*1.85+float2(3.55,4.21)*t);
    float2 wave=sin(p+0.55*fine+t*float2(-2.83,3.47)+
        sin(q.yx*0.76-drift.yx*sin(2.05*t)-2.24*t)*0.86);
    float2 fold=wave+0.43*wave.yx+0.32*fine;
    float width=clamp(footprint*22.,0.13,0.61);
    float2 lens=width/(width*width+fold*fold);
    float gain=dot(lens,float2(0.27,0.24))-0.52;
    return clamp(gain,-0.34,1.95)*0.76*smoothstep(0.015,0.19,depth)*
        (1.-smoothstep(0.012,0.065,footprint));
}

Ripples ripples(float3 p,float4 layer,float distance_m,float footprint,float strain,float contact) {
    bool river=layer.w<0.;
    float time=patch_time.w;
    float speed=length(layer.xy);
    float wind=saturate(length(weather.xy)*0.12);
    float rain=1.-exp(-weather.z/46.);
    float2 v=layer.xy+weather.xy*(river?0.016:0.028);
    float2 x=p.xz;
    // A long backtrace folds over itself in the fast shear layer at a
    // boulder. Cross-fade shorter, staggered traces there. Keep each clock
    // uniform over the surface so velocity gradients cannot reset it.
    float period=river ? 0.414 : 2.7027027;
    float phase=frac(time*(river ? 1./0.414 : 0.37));
    float phase2=frac(phase+0.5);
    float a=abs(2.*phase-1.);
    if(river)a=smoothstep(0.,1.,a);
    float2 first=x-v*((phase-0.5)*period);
    float2 second=x-v*((phase2-0.5)*period);
    // Bed-scale standing eddies break up the long phase fronts. Both
    // advected copies cross the same eddy as they travel downstream.
    if(river && distance_m<53.) {
        float2 eddy=sin(x*float2(3.41,5.19)+x.yx*float2(4.78,-2.64)+time*float2(0.53,-0.74));
        float2 roll=sin(x.yx*float2(6.37,-7.24)+1.67*eddy+time*float2(-1.21,0.9));
        float2 turn=(0.061*eddy+0.024*roll)*(1.-smoothstep(33.,53.,distance_m));
        first+=turn;
        second+=turn;
    }
    float3 g=wave_train(first,time,footprint);
    float3 h=wave_train(second,time,footprint);
    float3 signal=lerp(g,h,a);
    float agitation=river ? 0.32+0.48*min(1.6,speed)+0.25*wind : 0.025+0.24*wind+0.24*rain;
    float shoal=(1.-smoothstep(0.02,0.155,layer.z))*smoothstep(0.001,0.025,layer.z);
    float turbulence=river ? saturate((speed*0.54+strain*0.21)*shoal+0.75*contact) : 0.;
    // Supercritical shallows and the wakes of partially submerged rocks
    // disturb the current even when the blocking rock is off screen.
    float wake=river ? saturate(-layer.w-1.)*smoothstep(0.05,0.52,speed):0.;
    float froude=speed*rsqrt(9.81*max(0.055,layer.z));
    float rapid=river ? smoothstep(0.81,1.59,froude)*smoothstep(1.04,2.04,speed):0.;
    float breaking=saturate(0.60*rapid+1.21*wake+0.14*contact);
    turbulence=saturate(turbulence+breaking);
    signal*=agitation+0.79*turbulence;
    float3 crest=0.;
    if(river && distance_m<42.) {
        crest=lerp(broken_crests(first,time,breaking),broken_crests(second,time,breaking),a);
        // Stronger gradients along the current give the riffles their
        // transverse crests. Their phase remains continuous across a bend.
        float2 axis=layer.xy/max(speed,0.12);
        float2 slope=crest.xy+axis*dot(crest.xy,axis)*(0.73+0.31*breaking);
        signal.xy+=slope*((0.065*agitation+0.049*breaking)*
            (1.-smoothstep(0.032,0.14,footprint))*(1.-smoothstep(27.,42.,distance_m)));
    }
    // Stationary waves around gravel and shorter wind-driven capillaries.
    float filter=saturate(1.35-footprint*51.);
    float2 glint;
    if(river) {
        // Do not cross two regular gratings: that breaks reflected shade
        // into a repeating herringbone. Advect the small slopes with the
        // larger wave packets and attenuate each unresolved frequency.
        float3 k=float3(61.4,91.2,137.6);
        float3 u=float3(0.744,-0.341,0.957);
        float3 vdir=float3(0.668,0.940,-0.290);
        float2 carrier=x+0.021*crest.xy;
        float3 q=(u*carrier.x+vdir*carrier.y)*k-time*float3(21.5,27.1,34.4);
        q+=sin(q.zxy*0.12+q.yzx*0.058)*1.68;
        float3 short_wave=sin(q)*float3(0.73,0.52,0.31)*saturate(1.28-k*footprint*0.68);
        glint=clamp(float2(dot(u,short_wave),dot(vdir,short_wave)),-1.,1.);
    } else {
        float2 uv=x*float2(103.,132.)+float2(x.y,-x.x)*float2(81.,49.);
        glint=sin(uv-time*float2(26.,34.)+3.*sin(uv.yx*0.11));
    }
    signal.xy+=glint*filter*(0.004*wind+(river?0.011:0.006)*agitation+0.026*turbulence);
    if(rain>0.) {
        float2 advected=x-layer.xy*0.055;
        signal.xy+=capillaries(advected,time,rain,footprint)
            +capillaries(advected+float2(3.17,7.31),time+0.137,rain,footprint);
    }
    float4 rings=0.;
    float2 local=(x-shore.zw)*patch_time.z+0.5;
    if(all(local>0.) && all(local<1.)){
        rings=disturbance.SampleLevel(linear_clamp,local,0.);
        rings*=saturate(20.*min(min(local.x,local.y),min(1.-local.x,1.-local.y)));
    }
    float shoaling=smoothstep(0.,river ? 0.020:0.005,layer.z);
    float2 slopes=(signal.xy+rings.xy)*scattering.w*shoaling;
    slopes*=rsqrt(max(1.,dot(slopes,slopes)*2.));
    Ripples w;
    float2 tilt=edge_normal(x,layer.z);
    w.normal=normalize(float3(tilt.x-slopes.x,1.,tilt.y-slopes.y));
    w.convergence=(signal.z+rings.w)*scattering.w;
    w.froth=saturate((turbulence-0.34)*0.27)*smoothstep(0.74,0.98,abs(glint.x*glint.y))*filter;
    // Narrow bands feeding the same foam mask must not form a lattice
    // across reflected sky. Carry irregular flecks in both current phases.
    // Merge them into a continuous veil before a fleck spans one pixel.
    float resolved=1.-smoothstep(0.004,0.017,footprint);
    float bubbles=0.;
    if(resolved>0. && (contact>0. || breaking>0.006 || rings.z>0.)) {
        float2 bend=0.81*crest.xy+0.31*glint;
        float2 skew=float2(0.71,-0.46);
        float2 u=first*59.+bend;
        float2 v2=second*59.+bend;
        float fine=lerp(pockets(u+u.yx*skew),pockets(v2+v2.yx*skew),a);
        bubbles=clamp((fine-0.5)*2.97,-1.,1.)*resolved;
    }
    w.froth+=contact*0.24*smoothstep(0.37,0.95,bubbles+0.21*glint.x)*filter;
    if(breaking>0.006 && distance_m<44.) {
        float2 bend=0.29*crest.xy+0.073*glint*filter;
        // Shear only local offsets. Never stretch absolute world
        // coordinates by a direction that changes across the wake.
        float2 axis=layer.xy/max(speed,0.12);
        float2 shear=axis*dot(axis,bend)*(0.61*wake);
        float islands=lerp(pockets(first*6.25+bend-shear),pockets(second*6.25+bend-shear),a);
        float froth=lerp(pockets(first*23.3+1.74*bend-shear),pockets(second*23.3+1.74*bend-shear),a);
        float fizz=filter*(bubbles*0.155+glint.y*0.075+0.62*(froth-0.5));
        float threshold=0.87-0.31*breaking-0.075*wake;
        float white=smoothstep(threshold-0.083,threshold+0.17,islands+0.26*crest.z+fizz);
        float distant=1.-smoothstep(0.045,0.14,footprint);
        // The fast shoulder shears froth into thin strings of bubbles.
        // At distance retain the integrated coverage instead of the dots.
        float edge=wake*smoothstep(0.42,0.71,froth+0.25*crest.z+fizz);
        // Close up, the air fraction still varies inside the largest rafts.
        // Limit travel of the millimetre detail and filter it before it
        // becomes subpixel; distant coverage is independent of this octave.
        float flecks=0.;
        float detail=1.-smoothstep(0.001,0.0036,footprint);
        if(detail>0. && distance_m<4.) {
            // Cross-fade the small gaps just like their parent crests.
            // Keep their backtrace short enough to resolve at 60 Hz.
            float2 micro=x*238.+1.22*bend+0.11*glint;
            float2 drift=v*3.5;
            float t=frac(time*3.35);
            float q=lerp(air_gaps(micro-drift*(t-0.5)),air_gaps(micro-drift*(frac(t+0.5)-0.5)),abs(2.*t-1.));
            flecks=(0.21-q)*detail*(1.-smoothstep(2.,4.,distance_m));
        }
        float air=saturate(0.78+0.33*bubbles+0.89*flecks+0.1*glint.x);
        w.froth+=breaking*lerp(0.14*breaking,0.008+(0.59*white+0.32*edge)*air,distant)
              *smoothstep(0.,0.034,layer.z)*(1.-smoothstep(26.,44.,distance_m));
    }
    w.froth+=saturate(rings.z)*(0.17+0.83*smoothstep(-0.28,0.81,bubbles))*filter;
    w.roughness=clamp(0.023+0.066*agitation+0.058*rain+0.1*turbulence+0.045*saturate(distance_m*0.03),0.02,0.42);
    return w;
}
