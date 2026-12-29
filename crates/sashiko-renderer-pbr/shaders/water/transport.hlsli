// The opaque layer and the water prepass use the same jittered clip matrix.
float view_depth(float z) {
    return rcp(max(inverse_clip[2].w*z+inverse_clip[3].w,0.0000153));
}
float3 project_water(float3 p) {
    float4 clip=mul(float4(p,1.),water_clip);
    return float3(clip.xy*(0.5/max(clip.w,1.e-6))+0.5,clip.w);
}
uint2 coords(float2 uv,uint2 size) {
    return min(uint2(saturate(uv)*size),size-1);
}
float border(float2 uv) {
    float2 b=min(uv,1.-uv);
    return smoothstep(0.,0.042,min(b.x,b.y));
}
float3 land_uv(float3 p) {
    return float3((p.xz-terrain_uv.xy)*terrain_uv.zw,p.y);
}

// When the refracted hit leaves the viewport, the displacement due to
// the local slope is still known. Apply only this differential to the
// original underwater pixel. Never pull a dry foreground silhouette in.
float3 edge_bed(float3 original,float3 p,float3 incident,float3 ray,float2 uv,
                float depth,float distance_m,uint2 size) {
    float2 planar=incident.xz/absorption.w;
    planar*=rsqrt(max(0.01,1.-dot(planar,planar)));
    float2 delta=(ray.xz/max(0.22,-ray.y)-planar)*min(0.47,depth);
    float2 displacement=project_water(p+float3(delta.x,0.,delta.y)).xy-uv;
    // Avoid unbounded offsets on steep wave fronts. Fade over a few
    // pixels at the screen border, preserving the mean bed colour.
    float2 offset=displacement*rsqrt(1.+dot(displacement,displacement)*4900.);
    float2 tap=uv+offset;
    if(any(tap<=0.) || any(tap>=1.))return original;
    int3 px=int3(coords(tap,size),0);
    float bed=bed_z.Load(px);
    if(bed>=1. || water_z.Load(px)>=bed)return original;
    float height=eye.y+fog_ray(tap).y*view_depth(bed);
    float2 edge=min(tap,1.-tap)*size;
    float weight=smoothstep(0.,0.023,p.y-height)*smoothstep(0.5,6.,min(edge.x,edge.y))*
                 (1.-smoothstep(5.,10.,distance_m));
    return lerp(original,bed_color.SampleLevel(linear_clamp,tap,0.).rgb,weight);
}

// A close bed can move by hundreds of pixels under refraction. Fading
// from that hit to the straight view of the bed near the bottom of the
// screen shows the same stone twice. Limit the projected shift smoothly
// *before* tracing. Recover one ray to the same horizontal plane and
// trace against real opaque depth so a dry stone is still an occluder.
void fit_bed_ray(float3 p,float2 uv,float depth,float d,inout float3 ray,
                 inout float estimate,inout float3 q) {
    float2 shift=q.xy-uv;
    float2 room=lerp(uv,1.-uv,step(0.,shift));
    float2 k=shift/max(room*0.52,0.0005);
    // Fourth-order falloff leaves the centre of the view almost unchanged.
    float squeeze=rsqrt(sqrt(1.+dot(k*k,k*k)));
    float amount=(1.-squeeze)*(1.-smoothstep(8.,16.,d))*smoothstep(0.006,0.030,depth);
    float2 limited=uv+shift*(1.-amount);
    float3 r=fog_ray(limited);
    if(amount<0.0001 || r.y>=-0.05)return;
    float z=(p.y-depth-eye.y)/r.y;
    if(z<=0.)return;
    float3 span=(eye.xyz-p)+r*z;
    estimate=max(0.001,length(span));
    ray=span/estimate;
    q=float3(limited,z);
}

// Snell ray against opaque linear depth. A bracket along the ray avoids
// sampling the sky or a dry bank in front of the refracted bed.
float3 through_water(float3 p,float3 ray,float3 incident,float2 uv,float depth,float d,uint2 size,
                     float initial_gap,out float path,out float2 bed_xz) {
    float3 original=bed_color.Load(int3(coords(uv,size),0)).rgb;
    float estimate=depth/max(0.22,-ray.y);
    path=estimate;
    bed_xz=p.xz+ray.xz*path;
    float2 hit=uv;
    if(depth<0.001 || d>42.)return original;
    float lo=0.,hi=0.,weight=0.;
    float below=0.,above=initial_gap;
    float refine=(1.-smoothstep(5.,8.,d))*smoothstep(0.018,0.048,depth);
    float tolerance=max(lerp(0.001,0.00028,refine),d*0.00038);
    float3 q=project_water(p+ray*estimate);
    float3 refracted=ray;
    if(q.z>0. && d<16. && depth>0.006)
        fit_bed_ray(p,uv,depth,d,ray,estimate,q);
    bed_xz=p.xz+ray.xz*estimate;
    float length_m=estimate;
    [loop] for(uint i=0;i<6;++i){
        if(q.z<=0. || any(q.xy<=0.) || any(q.xy>=1.))break;
        int3 px=int3(coords(q.xy,size),0);
        float z=bed_z.Load(px);
        if(z>=1.)break;
        float actual=view_depth(z);
        float gap=actual-q.z;
        if(gap < 0.) {
            hi=length_m;
            below=-gap;
        } else {
            lo=length_m;
            above=gap;
        }
        if(abs(gap)<tolerance || i==5u) {
            float3 bottom=eye.xyz+fog_ray(q.xy)*actual;
            if(bottom.y>p.y+0.002 || water_z.Load(px)>=z)break;
            float2 margin=min(q.xy,1.-q.xy);
            float fade=lerp(0.008,0.042,smoothstep(7.,16.,d));
            weight=smoothstep(0.,fade,min(margin.x,margin.y))*
                   (1.-smoothstep(0.012+d*0.001,0.08+d*0.01,abs(gap)));
            // Keep optical length in units of the true Snell ray. Anchor
            // the incident light pattern on the object that we sampled.
            weight*=1.-smoothstep(22.,42.,d);
            float hit_depth=clamp(p.y-bottom.y,0.,depth*2.6+0.01);
            path=lerp(path,hit_depth/max(0.22,-refracted.y),weight);
            bed_xz=lerp(bed_xz,bottom.xz,weight);
            // Fade radiance, not coordinates. A partial hit must not
            // sample a dry stone lying between the two projected points.
            hit=q.xy;
            break;
        }
        // Near an exposed rock the bed estimate can be many times the
        // actual path. Bisection alone leaves bands of repeated texels.
        // First bracket the nearest crossing, then interpolate residuals
        // inside the bracket using the same six opaque depth samples.
        float t=0.5;
        if(i>=3u)t=lerp(0.5,clamp(above/max(above+below,1.e-7),0.06,0.94),refine);
        length_m=hi>0.?lerp(lo,hi,t):min(length_m*1.45+0.004,estimate*2.6+0.01);
        q=project_water(p+ray*length_m);
    }
    if(weight<0.999 && depth>0.012 && d<10.)
        original=edge_bed(original,p,incident,refracted,uv,depth,d,size);
    float3 bed=bed_color.SampleLevel(linear_clamp,hit,0.).rgb;
    return lerp(original,bed,weight);
}

// Project reflectance along the ray. The 4x4 min/max depth image handles
// empty space. Refine only crossings against full resolution depth.
float4 reflection_hit(float3 p,float3 ray,float d,uint2 size) {
    if(d>35.)return 0.;
    uint2 extent;
    depth_bounds.GetDimensions(extent.x,extent.y);
    float t=max(0.045,d*0.005);
    float last=0.;
    [loop] for(int i=0;i<15;++i) {
        float3 q=project_water(p+ray*t);
        if (q.z<=0. || any(q.xy<=0.) || any(q.xy>=1.))break;
        uint2 px=coords(q.xy,size);
        float2 r=depth_bounds.Load(int3(min(px/4,extent-1),0)).rg;
        if(q.z>=r.x*0.998){
            float z=bed_z.Load(int3(px,0));
            float gap=q.z-view_depth(z);
            if(gap>=0.) {
                float hi=t;
                [unroll] for(int j=0;j<4;++j) {
                    float m=(last+hi)*0.5;
                    float3 s=project_water(p+ray*m);
                    float v=view_depth(bed_z.Load(int3(coords(s.xy,size),0)));
                    if(v<s.z)hi=m;else last=m;
                }
                q=project_water(p+ray*hi);
                int3 at=int3(coords(q.xy,size),0);
                z=bed_z.Load(at);
                if(z>=1. || water_z.Load(at)<z)break;
                float dz=abs(view_depth(z)-q.z);
                float weight=border(q.xy)*(1.-smoothstep(0.025+0.02*t,0.12+0.09*t,dz));
                weight*=smoothstep(0.035,0.12,hi)*(1.-smoothstep(18.,35.,d));
                return float4(bed_color.SampleLevel(linear_clamp,q.xy,0.).rgb,weight);
            }
        }
        last=t;
        t=t*1.44+0.035;
    }
    return 0.;
}

float2 sky_uv(float3 ray) {
    return float2(0.5+atan2(ray.x,-ray.z)*0.15915494,asin(saturate(ray.y))*0.63661977);
}

// Outside the frame, intersect the terrain height field. This is a radiance
// estimate, with the same direct and diffuse energy as the camera's sky.
float3 reflected_environment(float3 p,float3 ray,float d,out float sun_clear) {
    float4 sky=upper_sky.SampleLevel(azimuth_wrap,sky_uv(ray),0.);
    sun_clear=sky.a;
    // An exposed reach still mirrors the opposite bank at grazing
    // incidence. Taper to the sky beyond the local valley, not at a bend.
    if(ray.y>0.82 || d>175.)return sky.rgb;
    float land_weight=1.-smoothstep(95.,175.,d);
    float t=max(0.11,0.014*d);
    float prev=t*0.5;
    [loop] for(int i=0;i<16;++i){
        float3 q=land_uv(p+ray*t);
        if(any(q.xy<=0.)||any(q.xy>=1.))break;
        float4 sample=land.SampleLevel(linear_clamp,q.xy,0.);
        if(q.z<sample.a-0.012) {
            float hi=t;
            [unroll] for(int j=0;j<3;++j) {
                float m=(prev+hi)*0.5;
                q=land_uv(p+ray*m);
                sample=land.SampleLevel(linear_clamp,q.xy,0.);
                if(q.z<sample.a)hi=m;else prev=m;
            }
            float2 delta=terrain_uv.zw*0.25;
            float sx=land.SampleLevel(linear_clamp,q.xy+float2(delta.x,0),0.).a-sample.a;
            float sz=land.SampleLevel(linear_clamp,q.xy+float2(0,delta.y),0.).a-sample.a;
            float3 n=normalize(float3(-sx,0.25,-sz));
            float3 sun=light_wind_z.rgb*saturate(dot(n,sun_wind_x.xyz));
            float3 shaded=sample.rgb*(diffuse.rgb*(0.50+0.50*n.y)+sun*0.78);
            shaded=aerial(daylight(dot(ray,sun_wind_x.xyz)),shaded,ray.y,t,false);
            float w=land_weight*smoothstep(0.05,0.25,t);
            sun_clear*=1.-w;
            return lerp(sky.rgb,shaded,w);
        }
        // Offscreen crowns, boulders and planks have both a lower and an
        // upper surface. Keep the gaps below trees and the bridge open.
        if(optical_flags.w>0. && t>0.16) {
            float2 uv=(p.xz+t*ray.xz-optical_flags.yz)*optical_flags.w;
            if(all(uv>0.) && all(uv<1.)) {
                // Height and diffuse intensity are premultiplied by cover
                // so filtering at a silhouette cannot pull a crown to y=0.
                float4 c=land.SampleLevel(linear_clamp,uv,1.);
                float y=q.z*c.a;
                if(c.a>0.07 && y>c.r && y<c.g) {
                    float level=saturate((y-c.r)/max(c.g-c.r,0.0001));
                    float3 tint=c.b>=0. ? float3(0.61,1.,0.28):float3(1.08,1.,0.87);
                    float3 albedo=tint*(abs(c.b)/c.a);
                    float incidence=saturate(sun_wind_x.y*0.75-0.42*dot(ray,sun_wind_x.xyz));
                    float3 hemi=diffuse.rgb*(0.4+0.45*level);
                    float3 sun=light_wind_z.rgb*incidence*(0.13+0.64*level);
                    float3 radiance=aerial(daylight(dot(ray,sun_wind_x.xyz)),albedo*(hemi+sun),ray.y,t,false);
                    float w=smoothstep(0.07,0.62,c.a)*land_weight*border(uv);
                    sun_clear*=1.-w;
                    return lerp(sky.rgb,radiance,w);
                }
            }
        }
        prev=t;
        t=t*1.51+0.093;
    }
    return sky.rgb;
}
