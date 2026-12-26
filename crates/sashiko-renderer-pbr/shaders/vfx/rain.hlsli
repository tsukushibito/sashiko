// Read-only procedural rain. Positions are periodic in world coordinates;
// the moving window only selects a copy and tapers the outer boundary.
void rain_particle(Run b,uint lane,uint seed,inout Particle p) {
    float shutter=exposure.y;
    float3 head,tail;
    float diameter,weight;
    float3 tint=float3(0.88,0.94,1.);
    float kind=b.scatter.w;
    float soft=0.018;
    if (kind==3.) {
        float3 random=noise(seed);
        float radius=b.origin.w;
        float3 velocity=b.spread.xyz;
        // Stable per-class drift is integrated on the fixed clock by the host.
        float3 rel=random*radius+b.origin.xyz-eye.xyz;
        rel-=2.*radius*floor(rel/(2.*radius)+0.5);
        head=rel+eye.xyz;
        float d=length(rel);
        weight=b.velocity.y*(1.-smoothstep(0.78*radius,radius,d));
        if(b.spread.w>0.) weight*=smoothstep(b.spread.w*0.78,b.spread.w,d);
        float band=dot(head.xz,b.axis.xy)+b.axis.z;
        weight*=1.-smoothstep(0.,1.,abs(band));
        float3 gust=noise(seed^349581u);
        float phase=dot(head,float3(0.17,0.26,-0.19))+gust.x;
        head.xz+=gust.yz*0.12*sin(phase);
        velocity.xz+=gust.yz*(0.12*dot(velocity,float3(0.17,0.26,-0.19))*cos(phase));
        if (b.wind.y>0. && head.y<b.wind.x) {
            float2 roof=head.xz+velocity.xz*((b.wind.x-head.y)/velocity.y);
            if (all(roof>=b.acceleration.xy) && all(roof<=b.acceleration.zw)) weight=0.;
        }
        tail=head-velocity*shutter;
        // The least focused foreground samples must not read as solid rods.
        weight*=lerp(0.45,1.,smoothstep(0.4,2.3,d));
        diameter=b.velocity.x*(1.+0.12*gust.z);
        soft=0.09;
    } else if(kind==4.) {
        float4 h=lane==0 ? b.origin : (lane==1 ? b.velocity : (lane==2 ? b.wind : b.color));
        float4 t=lane==0 ? b.spread : (lane==1 ? b.acceleration : (lane==2 ? b.axis : b.rect));
        head=h.xyz;
        tail=t.xyz;
        diameter=h.w;
        weight=t.w;
        soft=0.004;
    } else {
        // A short-lived corrugated rim, a delayed jet, then ballistic droplets.
        float3 n=b.spread.xyz;
        float3 u=normalize(cross(n,abs(n.y)>0.9 ? float3(1,0,0) : float3(0,1,0)));
        float3 v=cross(n,u);
        float age=b.origin.w;
        float speed=b.spread.w;
        float3 rand=noise(seed);
        float3 anchor=b.origin.xyz;
        float size=b.velocity.w;
        float3 drift=b.velocity.xyz;
        float mud=b.acceleration.x;
        float crown=b.acceleration.y;
        float jet=b.acceleration.z;
        float film=b.acceleration.w;
        tint=lerp(tint,float3(0.19,0.105,0.052),mud);
        soft=0.0007;
        if(lane==0 && film>0.) {
            // Brief interruption of a surface reflection at contact.
            head=anchor+n*0.00055;
            tail=head;
            diameter=size*(2.+10.*saturate(age*12.));
            weight=film*0.26*(1.-smoothstep(0.,0.15,age));
            tint*=0.025;
            soft=0.0003;
        } else if (lane+1==uint(b.style.x) && speed>0.55) {
            // Diffuse fine ejecta, integrated over the unresolved droplets.
            head=anchor+drift*age+n*age*0.39;
            tail=head;
            diameter=0.018+age*0.63;
            weight=0.026*speed*(1.-smoothstep(0.02,0.15,age));
        } else if(crown>0. && lane<12) {
            float t=saturate(age/0.047);
            float a=lane*0.52359878+rand.z*0.09;
            float3 radial=u*cos(a)+v*sin(a);
            float3 base=anchor+radial*(size*(0.68+1.85*t))+drift*age;
            float rise=sin(3.14159*t);
            float h=size*(0.48+1.97*crown*(1.+0.55*rand.y))*rise;
            head=base+n*h+radial*size*(0.42+1.75*t+rand.x*0.32)*rise;
            tail=base+n*0.00025;
            diameter=size*(0.52+0.77*t);
            float spec=abs(dot(radial,normalize(eye.xyz-anchor)));
            tint*=0.32+1.6*spec*spec;
            weight=0.38*crown*(1.-t*t)*(0.82+rand.x*0.27);
        } else if(jet>0. && lane==12) {
            float t=saturate((age-0.024)/0.074);
            tail=anchor+drift*age;
            head=tail+n*size*(7.*jet*t*(1.-t)*4.);
            diameter=size*(1.4-t);
            weight=jet*0.53*sin(3.14159*t);
        } else {
            float a=rand.x*3.14159;
            float3 launch=speed*((0.48+rand.y*0.38)*n+
                                  (0.60+0.41*rand.z)*(u*cos(a)+v*sin(a)))+drift;
            head=anchor+launch*age-float3(0.,4.905*age*age,0.);
            float t=max(0.,age-shutter);
            tail=anchor+launch*t-float3(0.,4.905*t*t,0.);
            diameter=size*(0.24+0.17*rand.z);
            float above=dot(head-anchor,n);
            weight=(above>0. ? 1.85 : 0.)*(1.-smoothstep(0.075,0.16,age));
        }
    }
    float3 ray=head-eye.xyz;
    float d=length(ray);
    float3 dir=ray/max(0.0001,d);
    float facing=dot(dir,sun_wind_x.xyz);
    float glint=pow(saturate(facing),32.)+0.25*pow(saturate(-facing),8.);
    float sky=exposure.z*(0.73+0.26*saturate(-dir.y));
    float3 key=light_wind_z.rgb/max(dimensions.w,0.000001);
    float3 light=(sky+key*(0.043+glint*0.9))*tint;
    if(kind!=5.) weight*=smoothstep(0.24,0.84,d);
    p.origin=float4(head,diameter);
    p.axis=float4(tail,1.);
    p.color=float4(min(light,65504.),weight);
    // Negative style.w selects analytic coverage in the fragment shader.
    p.style=float4(0.,0.,soft,-1.);
    p.misc=float4(0.,0.,1.,0.);
}
