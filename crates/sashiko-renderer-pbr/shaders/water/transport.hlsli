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

// Free-surface samples a few centimetres upstream and downstream. The
// depth window excludes silhouettes far in front (e.g. an overhanging tree).
// A dry solid at the contact can deflect a moving current even in deep water.
float obstruction(float3 p, float2 offset, uint2 size) {
    float3 q=project_water(p+float3(offset.x,0.,offset.y));
    if(q.z<0. || any(q.xy<=0.) || any(q.xy>=1.))return 0.;
    int3 tap=int3(coords(q.xy,size),0);
    float bed=bed_z.Load(tap);
    if(water_z.Load(tap)<bed)return 0.;
    float separation=q.z-view_depth(bed);
    return smoothstep(-0.006,0.012,separation)*(1.-smoothstep(0.06,0.14,separation));
}

// Snell ray against opaque linear depth. A bracket along the ray avoids
// sampling the sky or a dry bank in front of the refracted bed.
float3 through_water(float3 p,float3 ray,float2 uv,float depth,float d,uint2 size,
                     out float path,out float2 hit) {
    float3 original=bed_color.Load(int3(coords(uv,size),0)).rgb;
    float estimate=depth/max(0.22,-ray.y);
    path=estimate;
    hit=uv;
    if(depth<0.001 || d>42.)return original;
    float lo=0.,hi=0.,weight=0.;
    float3 q=project_water(p+ray*estimate);
    float length_m=estimate;
    [loop] for(uint i=0;i<6;++i){
        if(q.z<=0. || any(q.xy<=0.) || any(q.xy>=1.))break;
        int3 px=int3(coords(q.xy,size),0);
        float z=bed_z.Load(px);
        if(z>=1.)break;
        float actual=view_depth(z);
        float gap=actual-q.z;
        if(gap < 0.)hi=length_m;else lo=length_m;
        if(abs(gap)<max(0.001,d*0.00038) || i==5u) {
            float3 bottom=eye.xyz+fog_ray(q.xy)*actual;
            if(bottom.y>p.y+0.002 || water_z.Load(px)>=z)break;
            weight=border(q.xy)*(1.-smoothstep(0.012+d*0.001,0.08+d*0.01,abs(gap)));
            path=lerp(estimate,length_m,weight);
            hit=lerp(uv,q.xy,weight);
            break;
        }
        length_m=hi>0.?0.5*(lo+hi):min(length_m*1.45+0.004,estimate*2.6+0.01);
        q=project_water(p+ray*length_m);
    }
    float3 bed=bed_color.SampleLevel(linear_clamp,hit,0.).rgb;
    return lerp(original,bed,weight*(1.-smoothstep(22.,42.,d)));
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
    if(ray.y>0.82 || d>65.)return sky.rgb;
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
            float w=(1.-smoothstep(36.,65.,d))*smoothstep(0.05,0.25,t);
            sun_clear*=1.-w;
            return lerp(sky.rgb,shaded,w);
        }
        prev=t;
        t=t*1.51+0.093;
    }
    return sky.rgb;
}
