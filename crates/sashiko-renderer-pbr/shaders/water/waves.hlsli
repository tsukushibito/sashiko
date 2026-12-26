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
Ripples ripples(float3 p,float4 layer,float distance_m,float footprint,float strain,uint2 size) {
    bool river=layer.w<0.;
    float time=patch_time.w;
    float speed=length(layer.xy);
    float wind=saturate(length(weather.xy)*0.12);
    float rain=1.-exp(-weather.z/46.);
    float2 v=layer.xy+weather.xy*(river?0.016:0.028);
    float2 x=p.xz;
    float phase=frac(time*0.37);
    float phase2=frac(phase+0.5);
    float a=abs(2.*phase-1.);
    float3 g=wave_train(x-v*((phase-0.5)*2.7027027),time,footprint);
    float3 h=wave_train(x-v*((phase2-0.5)*2.7027027),time,footprint);
    float3 signal=lerp(g,h,a);
    float agitation=river ? 0.37+0.39*min(1.6,speed)+0.25*wind : 0.025+0.24*wind+0.24*rain;
    float shoal=(1.-smoothstep(0.02,0.155,layer.z))*smoothstep(0.001,0.025,layer.z);
    float contact=0.;
    if(river && speed>0.08 && distance_m<10.) {
        float2 dx=(0.065/speed)*layer.xy;
        contact=max(obstruction(p,dx,size),0.77*obstruction(p,-dx,size));
        contact*=smoothstep(0.08,0.76,speed)*(1.-smoothstep(4.,10.,distance_m));
    }
    float turbulence=river ? saturate((speed*0.54+strain*0.21)*shoal+0.75*contact) : 0.;
    signal*=agitation+0.54*turbulence;
    // Stationary waves around gravel and shorter wind-driven capillaries.
    float2 uv=x*float2(103.,132.)+float2(x.y,-x.x)*float2(81.,49.);
    float2 glint=sin(uv-time*float2(26.,34.)+3.*sin(uv.yx*0.11));
    float filter=saturate(1.35-footprint*51.);
    signal.xy+=glint*filter*(0.004*wind+0.006*agitation+0.022*turbulence);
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
    w.froth=saturate((turbulence-0.34)*0.6)*smoothstep(0.74,0.98,abs(glint.x*glint.y))*filter;
    float bubbles=sin(dot(x,float2(385.,146.))+glint.y*3.)*cos(dot(x,float2(-97.,409.)));
    w.froth+=contact*0.32*smoothstep(0.37,0.95,bubbles+0.21*glint.x)*filter;
    w.froth+=saturate(rings.z)*(0.17+0.83*smoothstep(-0.28,0.81,bubbles))*filter;
    w.roughness=clamp(0.023+0.066*agitation+0.058*rain+0.1*turbulence+0.045*saturate(distance_m*0.03),0.02,0.42);
    return w;
}
