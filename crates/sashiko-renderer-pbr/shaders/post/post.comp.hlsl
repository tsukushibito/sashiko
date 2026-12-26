// One writer per pixel. Every gather clamps to the extent of its own level.
cbuffer CameraPost : register(b0,space0) {
    float4 bloom; // intensity, threshold, knee, spread
    float4 tone;  // saturation, contrast, render-pixel jitter
    float4 balance;
    float4 lift;
    float4 power_rgb;
    float4 gain;
    float4 effect[19];
};
Texture2D<float4> source : register(t1,space0);
#if defined(POST_BLUR) || defined(POST_FOCUS)
Texture2D<float4> aux : register(t2,space0);
Texture2D<float> depth : register(t3,space0);
#endif
#ifdef POST_TRACE
Texture2D<float4> normals : register(t2,space0);
Texture2D<float4> fine_z : register(t3,space0);
Texture2D<float4> mid_z : register(t4,space0);
Texture2D<float4> coarse_z : register(t5,space0);
Texture2D<float> depth : register(t6,space0);
#endif
#ifdef POST_REFLECT
Texture2D<float4> normals : register(t2,space0);
Texture2D<float4> specular : register(t3,space0);
Texture2D<float4> hits : register(t4,space0);
Texture2D<float> depth : register(t5,space0);
#endif
#if defined(POST_HORIZON) || defined(POST_DEFOCUS) || defined(POST_FLARE) || defined(POST_ZPAIR)
Texture2D<float> depth : register(t2,space0);
#endif
#ifdef POST_OCCLUDE
Texture2D<float4> normals : register(t2,space0);
Texture2D<float4> indirect : register(t3,space0);
Texture2D<float4> occlusion : register(t4,space0);
Texture2D<float> depth : register(t5,space0);
#endif
#if defined(POST_UP) || defined(POST_FINISH)
Texture2D<float4> lower : register(t2,space0);
#endif
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> result : register(u0,space1);
int2 extent_of(Texture2D<float4> tex){
    uint w,h,m;tex.GetDimensions(0,w,h,m);return int2(w,h);
}
float4 tap(Texture2D<float4> tex,int2 p,int2 end) {
    return tex.Load(int3(clamp(p,0,end),0));
}
float3 smooth_rgb(Texture2D<float4> tex,float2 uv){
    int2 size=extent_of(tex);
    float2 q=clamp(uv*size-0.5,0.,float2(size-1));
    int2 p=int2(q);
    float2 t=frac(q);
    int2 end=size-1;
    return lerp(lerp(tap(tex,p,end).rgb,tap(tex,p+int2(1,0),end).rgb,t.x),
                lerp(tap(tex,p+int2(0,1),end).rgb,tap(tex,p+1,end).rgb,t.x),t.y);
}
float3 extract_color(float3 rgb) {
    float peak=max(rgb.r,max(rgb.g,rgb.b));
    float k=max(0.00001,bloom.z*bloom.y);
    float x=clamp(peak-bloom.y+k,0.,2.*k);
    return max(rgb,0.)*(max(peak-bloom.y,0.25*x*x/k)/max(peak,0.00001));
}
float3 grade(float3 rgb){
    float3 c=max(0.,rgb*balance.rgb+lift.rgb);
    c=gain.rgb*pow(c,power_rgb.rgb);
    c=0.18*pow(max(c/0.18,0.),tone.y);
    return max(0.,lerp(dot(c,float3(0.2126,0.7152,0.0722)).xxx,c,tone.x));
}
#if defined(POST_HORIZON) || defined(POST_OCCLUDE) || defined(POST_DEFOCUS) || defined(POST_FOCUS) || defined(POST_BLUR) || defined(POST_TRACE) || defined(POST_REFLECT) || defined(POST_ZPAIR) || defined(POST_FLARE)
// Optics reads the resolved color, but depth and velocity still live on
// the jittered geometry grid. Use the actual dimensions, including odd sizes.
int2 raster_at(int2 p, int2 display, int2 raster) {
    float2 sample_at = (float2(p)+0.5)*float2(raster)/float2(display) + tone.zw;
    return clamp(int2(floor(sample_at)), 0, raster-1);
}
int2 depth_size(){uint w,h,m;depth.GetDimensions(0,w,h,m);return int2(w,h);}
float4 world_at(int2 pixel,int2 size){
    pixel=clamp(pixel,0,size-1);
    float z=depth.Load(int3(pixel,0));
    float2 ndc=(pixel+0.5)*2./size-1.;
    float4 pos=effect[1]*ndc.x+effect[2]*ndc.y+effect[3]*z+effect[4];
    float d=rcp(max(1.e-7,pos.w));
    return float4(pos.xyz*d,z>=1.?65504.:min(d,65504.));
}
#endif
#ifdef POST_HORIZON
// Integrate the cosine-weighted visible arc on both sides of each slice.
float integrate_arc(float a,float n){
    return (cos(n)+2.*a*sin(n)-cos(2.*a-n))*0.25;
}
// Specialize the tap count once per quality setting. The rays in a
// slice are independent and can issue their depth loads together.
float4 integrate_horizon(int2 pixel, int2 size, int2 q, float4 center, float3 N,
                         float3 V, float radius, int slices, int steps){
    float visibility=0.;
    float phase=frac(52.982*frac(dot(float2(pixel),float2(0.06711,0.00584))));
    for(int i=0;i<slices;i++){
        float r=(i+phase)*3.14159265/slices;
        float2 D=float2(cos(r),sin(r));
        float3 axis=effect[1].xyz*D.x/size.x+effect[2].xyz*D.y/size.y;
        float3 B=normalize(cross(V,axis));
        float3 tangent=cross(B,V);
        float2 slice=float2(dot(N,V),dot(N,tangent));
        float n=atan2(slice.y,max(slice.x,1.e-5));
        float2 best=-1.;
        [unroll] for(int j=1;j<=steps;j++){
            int2 offset=int2(round(D*max(1.,radius*float(j*j)/(steps*steps))));
            [unroll]for(int side=0;side<2;side++){
                float3 delta=world_at(q+(side==0?-offset:offset),size).xyz-center.xyz;
                float d2=dot(delta,delta);
                float cosine=dot(delta,V)*rsqrt(max(d2,1.e-9));
                float fade=saturate(1.-d2/(effect[0].y*effect[0].y));
                if(d2>1.e-7)best[side]=max(best[side],lerp(-1.,cosine,fade));
            }
        }
        float2 angle=acos(clamp(best,-1.,1.));
        visibility+=length(slice)*(integrate_arc(max(-angle.x,n-1.570796),n)+integrate_arc(min(angle.y,n+1.570796),n));
    }
    return float4(saturate(visibility/slices),center.w,0.,0.);
}
float4 horizon(int2 pixel){
    int2 size=depth_size();
    int2 q=min(pixel*2+1,size-1);
    float4 center=world_at(q,size);
    float3 N=tap(source,q,extent_of(source)-1).xyz;
    if(center.w>=65504.||dot(N,N)<0.1)return float4(1.,center.w,0.,0.);
    float3 V=normalize(effect[9].xyz-center.xyz);
    float radius=clamp(effect[0].y*size.y*effect[9].w/center.w,2.,48.);
    [branch] if(effect[0].w>0.)return integrate_horizon(pixel,size,q,center,N,V,radius,4,5);
    return integrate_horizon(pixel,size,q,center,N,V,radius,2,3);
}
#endif
#if defined(POST_DEFOCUS) || defined(POST_FOCUS)
// Thin lens. Signed circle radius in pixels on a 36 mm wide sensor.
float coc(float z,float width){
    float focus=effect[11].x, f=effect[11].y*0.001;
    float radius=width*f*f/(0.072*effect[11].z*(focus-f));
    return clamp(radius*(1.-focus/max(z,0.0001)),-effect[11].w,effect[11].w);
}
#endif
#ifdef POST_DEFOCUS
float4 defocus(int2 p){
    int2 size=extent_of(source), q=min(p*2+1,size-1);
    int2 raster=depth_size();
    float z=world_at(raster_at(q,size,raster),raster).w;
    float radius=coc(z,size.x);
    float3 sum=tap(source,q,extent_of(source)-1).rgb;
    float weights=1.;
    if(abs(radius)>0.5){
        int samples=effect[0].w>0.?16:8;
        for(int i=0;i<samples;i++){
            float a=2.399963*float(i);
            float r=abs(radius)*sqrt((i+0.5)/samples);
            int2 xy=clamp(q+int2(round(float2(cos(a),sin(a))*r)),0,size-1);
            float other=world_at(raster_at(xy,size,raster),raster).w;
            // Do not gather across the focus plane or through an occluder.
            float weight=saturate(1.5+abs(coc(other,size.x))-r);
            weight*=radius>0.?smoothstep(0.8,1.,other/z):smoothstep(0.8,1.,z/other);
            sum+=weight*tap(source,xy,extent_of(source)-1).rgb;
            weights+=weight;
        }
    }
    return float4(sum/weights,radius);
}
#endif
#ifdef POST_TRACE
float4 trace_reflection(int2 pixel){
    int2 size=depth_size(), q=min(pixel*2+1,size-1);
    float4 surface=tap(normals,q,extent_of(normals)-1);
    float4 pos=world_at(q,size);
    float cutoff=effect[18].w;
    if(pos.w>=65504. || dot(surface.xyz,surface.xyz)<0.5 || surface.w>=cutoff)return 0.;
    float3 v=normalize(pos.xyz-effect[9].xyz);
    float3 ray=reflect(v,normalize(surface.xyz));
    float4 dir=effect[5]*ray.x+effect[6]*ray.y+effect[7]*ray.z;
    float2 screen=float2(q)+0.5;
    float2 ndc=screen*2./size-1.;
    float2 dp=(dir.xy-ndc*dir.w)*0.5*size;
    float slope=length(dp);
    if(slope<1.e-4)return 0.;
    float2 axis=dp/slope;
    float t=2.5;
    int level=0;
    int budget=effect[0].w>0.?36:18;
    int2 fine_end=extent_of(fine_z)-1;
    int2 mid_end=extent_of(mid_z)-1;
    int2 coarse_end=extent_of(coarse_z)-1;
    // Traverse successively larger min/max cells. Convert projected
    // distance to ray length before comparing linear camera depths.
    for(int i=0;i<budget;i++){
        float2 at=screen+axis*t;
        float k=slope-dir.w*t;
        if(!all(at>=0.)||!all(at<size)||!(k>1.e-4))break;
        float travel=pos.w*t/k;
        float z=pos.w+travel*dir.w;
        if(travel>90.||z<=0.05)break;
        int2 xy=int2(at);
        // Step zero always tests the fine level. A coarse cell is only
        // reached after advancing, so its nearest depth suffices to
        // decide whether to descend. Confirm hits at full resolution.
        float nearest;
        if(level==2)nearest=coarse_z.Load(int3(min(xy>>3,coarse_end),0)).x;
        else if(level==1)nearest=mid_z.Load(int3(min(xy>>2,mid_end),0)).x;
        else nearest=fine_z.Load(int3(min(xy>>1,fine_end),0)).x;
        if(z>=nearest){
            if(level>0){
                level--;
                t=max(2.5,t-float(1u<<level));
                continue;
            }
            float thickness=0.055+0.012*z;
            float delta=z-world_at(xy,size).w;
            if(delta>=0. && delta<thickness && i>0){
                float3 n=tap(normals,xy,extent_of(normals)-1).xyz;
                float2 edge=min(at,size-at)/size;
                float conf=saturate(min(edge.x,edge.y)*12.)*saturate(-dot(ray,n)*4.);
                conf*=saturate((cutoff-surface.w)*5.)*saturate(1.-travel/90.);
                return float4(tap(source,xy,extent_of(source)-1).rgb,conf);
            }
            if(delta>thickness)break;
        }
        t+=float(1u<<level);
        level=min(2,level+1);
    }
    return 0.;
}
#endif
#ifdef POST_OCCLUDE
// Each 8x8 group needs 4x4 half-resolution samples plus a one-cell
// border. Keep the clamped source location for the spatial weights.
groupshared float4 ao_tile[36];
groupshared float3 ao_normals[36];
void load_occlusion_tile(uint2 origin,uint lane){
    if(lane<36u){
        int2 q=int2(origin)/2 + int2(lane%6u,lane/6u) - 1;
        q=clamp(q,0,extent_of(occlusion)-1);
        ao_tile[lane]=float4(occlusion.Load(int3(q,0)).rg,float2(q*2+1));
        ao_normals[lane]=tap(normals,q*2+1,extent_of(normals)-1).xyz;
    }
    // Include out-of-bounds lanes at the right and bottom edges.
    GroupMemoryBarrierWithGroupSync();
}
#endif
[numthreads(8,8,1)]
void main(uint3 id:SV_DispatchThreadID){
#ifdef POST_OCCLUDE
    uint2 local=id.xy%8u;
    load_occlusion_tile(id.xy-local,local.y*8u+local.x);
#endif
    uint w,h;result.GetDimensions(w,h);
    if(id.x>=w||id.y>=h)return;
    int2 p=int2(id.xy),end=extent_of(source)-1;
    float2 uv=(float2(p)+0.5)/float2(w,h);
    float4 base=tap(source,p,end);
    float3 c=base.rgb;
#ifdef POST_HORIZON
    result[p]=horizon(p);
    return;
#elif defined(POST_OCCLUDE)
    int2 size=depth_size();
    float z=world_at(p,size).w;
    float3 n=tap(normals,p,extent_of(normals)-1).xyz;
    float4 bounce=tap(indirect,p,extent_of(indirect)-1);
    if(z<65504. && dot(n,n)>0.1){
        float sum=0.,weight=0.;
        float depthScale=32./max(1.,z*0.1);
        [unroll]for(int j=-1;j<=1;j++) [unroll]for(int i=-1;i<=1;i++){
            int2 tile=int2(local/2u)+1+int2(i,j);
            int at=tile.y*6+tile.x;
            float4 sample_ao=ao_tile[at];
            float3 normal=ao_normals[at];
            float w0=saturate(dot(normal,n));
            float2 delta=sample_ao.zw-float2(p);
            float wt=w0*w0*exp2(-abs(z-sample_ao.y)*depthScale-0.23*dot(delta,delta));
            sum+=wt*sample_ao.x; weight+=wt;
        }
        float ao=weight>0.0001?sum/weight:1.;
        // Material AO is already present. Only add missing occlusion.
        c-=bounce.rgb*saturate((bounce.w-ao)*effect[0].x/max(bounce.w,0.001));
    }
#elif defined(POST_ZPAIR) || defined(POST_ZREDUCE)
    float lo=65504.,hi=0.;
    [unroll]for(int j=0;j<2;j++)[unroll]for(int i=0;i<2;i++){
        int2 q=p*2+int2(i,j);
#ifdef POST_ZPAIR
        float z=world_at(q,depth_size()).w;
        float2 bounds=dot(tap(source,q,end).xyz,tap(source,q,end).xyz)>0.1?z.xx:float2(65504.,65504.);
#else
        float2 bounds=tap(source,q,end).xy;
#endif
        lo=min(lo,bounds.x);hi=max(hi,bounds.y);
    }
    result[p]=float4(lo,hi,effect[16].w,0.);
    return;
#elif defined(POST_TRACE)
    result[p]=trace_reflection(p);
    return;
#elif defined(POST_REFLECT)
    float4 taps[4];
    int2 neighbors[4];
    float confidence=0.;
    [unroll]for(int j=0;j<2;j++)[unroll]for(int i=0;i<2;i++){
        int2 q=clamp((p+1)/2-1+int2(i,j),0,extent_of(hits)-1);
        float4 hit=hits.Load(int3(q,0));
        neighbors[j*2+i]=q;
        taps[j*2+i]=hit;
        confidence+=hit.w;
    }
    // If all four rays missed, the environment reflection in base is final.
    [branch] if(confidence>0.){
        float4 n=tap(normals,p,extent_of(normals)-1);
        float4 fallback=tap(specular,p,extent_of(specular)-1);
        [branch] if(n.w<effect[18].w && fallback.w>0.){
            float z=world_at(p,depth_size()).w;
            // Even a miss contributes its geometric weight to the denominator.
            float4 sum=0.; float weight=0.;
            [unroll]for(int k=0;k<4;k++){
                int2 q=neighbors[k];
                float4 hit=taps[k];
                float3 other=tap(normals,q*2+1,extent_of(normals)-1).xyz;
                float d=world_at(q*2+1,depth_size()).w;
                float2 delta=float2(q*2+1-p);
                float wt=exp2(-0.5*dot(delta,delta))*saturate(20.*dot(n.xyz,other)-19.);
                wt*=saturate(1.-abs(d-z)/max(0.05,z*0.025));
                sum+=float4(hit.rgb,1.)*(hit.w*wt);
                weight+=wt;
            }
            // Replace only the part of the environment covered by a reliable hit.
            c+=effect[16].w*(sum.rgb*fallback.w-sum.w*fallback.rgb)/max(0.25,weight);
        }
    }
#elif defined(POST_FLARE)
    float2 sun=effect[17].xy;
    if(all(sun>0.)&&all(sun<1.)&&effect[17].z>0.){
        float visible=0.;
        int2 size=depth_size();
        [unroll]for(int y=-1;y<=1;y++)[unroll]for(int x=-1;x<=1;x++){
            int2 q=clamp(int2(sun*size)+int2(x,y)*max(1,size.y/240),0,size-1);
            visible+=depth.Load(int3(q,0))>=1.?1.:0.;
        }
        sun-=tone.zw/float2(size);
        float2 aspect=float2(float(w)/h,1.);
        float2 d=(uv-sun)*aspect;
        float2 ghost=(uv-0.5+0.6*(sun-0.5))*aspect;
        float2 ring=(uv-0.5-0.32*(sun-0.5))*aspect;
        float3 glow=float3(1.,0.79,0.53)*exp2(-42.*dot(d,d));
        glow+=float3(0.09,0.16,0.14)*exp2(-360.*dot(ghost,ghost));
        glow+=float3(0.14,0.08,0.04)*saturate(1.-90.*abs(length(ring)-0.065));
        c+=glow*(visible/9.)*effect[17].z;
    }
#elif defined(POST_LENS)
    float2 d=uv-0.5;
    float r=dot(d,d)*2.;
    if(effect[18].y>0.){
        float2 shift=effect[18].y*2.*d*r/float2(w,h);
        c.r=smooth_rgb(source,uv+shift).r;
        c.b=smooth_rgb(source,uv-shift).b;
    }
    c*=1.-effect[18].z*r*r;
    float noise=frac(52.982*frac(dot(float2(p)+effect[16].z,float2(0.06711,0.00584))));
    c=saturate(c+effect[18].x*(noise-0.5)*sqrt(saturate(c*(1.-c))));
#elif defined(POST_BLUR)
    int2 raster=depth_size();
    int2 display=int2(w,h);
    int2 pixel=raster_at(p,display,raster);
    float4 mv=tap(aux,pixel,extent_of(aux)-1);
    if(mv.z>0.){
        float4 pos=world_at(pixel,raster);
        float4 worldPos=pos.w>=65504.?float4(pos.xyz-effect[9].xyz,0.):float4(pos.xyz,1.);
        float4 prev=effect[12]*worldPos.x+effect[13]*worldPos.y+effect[14]*worldPos.z+effect[15]*worldPos.w;
        if(prev.w>0.){
            float2 raster_uv=(float2(pixel)+0.5)/float2(raster);
            float2 camera=(prev.xy/prev.w-(2.*raster_uv-1.))*float2(raster)*0.5;
            float2 v=((mv.xy-camera)*effect[10].x+(camera-effect[16].xy)*effect[10].y)*effect[10].z;
            v*=float2(display)/float2(raster);
            float speed=length(v);
            if(speed>0.75){
                v*=min(1.,effect[10].w/speed);
                float weight=1.;
                int samples=min(effect[0].w>0.?12:6,int(ceil(min(speed,effect[10].w))));
                for(int i=0;i<samples;i++){
                    float t=(i+0.5)/samples-0.5;
                    int2 q=clamp(p+int2(round(v*t)),0,end);
                    float4 neighbor=tap(aux,raster_at(q,display,raster),extent_of(aux)-1);
                    float wt=saturate(1.-abs(neighbor.w-mv.w)/max(0.02,mv.w*0.05));
                    wt*=saturate(1.-length(neighbor.xy-mv.xy)/max(4.,length(mv.xy)));
                    c+=tap(source,q,end).rgb*wt;
                    weight+=wt;
                }
                c/=weight;
            }
        }
    }
#elif defined(POST_DEFOCUS)
    result[p]=defocus(p);
    return;
#elif defined(POST_FOCUS)
    int2 raster=depth_size();
    float radius=coc(world_at(raster_at(p,int2(w,h),raster),raster).w,w);
    float3 sum=0.;float weight=0.;
    int2 start=(p+1)/2-1;
    [unroll]for(int j=0;j<2;j++)[unroll]for(int i=0;i<2;i++){
        int2 q=start+int2(i,j);
        float4 blurred=tap(aux,q,extent_of(aux)-1);
        float2 d=float2(q*2+1-p);
        float wt=saturate(1.-abs(blurred.w-radius)/max(0.75,abs(radius)*0.35))*exp2(-0.6*dot(d,d));
        sum+=blurred.rgb*wt;
        weight+=wt;
    }
    c=lerp(c,sum/max(0.0001,weight),smoothstep(0.5,2.,abs(radius))*saturate(weight*10.));
#elif defined(POST_SHARPEN)
    float3 a=tap(source,p+int2(-1,0),end).rgb;
    float3 b=tap(source,p+int2(1,0),end).rgb;
    float3 d=tap(source,p+int2(0,-1),end).rgb;
    float3 e=tap(source,p+int2(0,1),end).rgb;
    float3 lo=min(min(a,b),min(d,e));
    float3 hi=max(max(a,b),max(d,e));
    float3 amount=sqrt(saturate(min(lo,1.-hi)/max(0.01,hi)));
    c=clamp(c+(c-(a+b+d+e)*0.25)*amount*effect[0].z,min(c,lo),max(c,hi));
#elif defined(POST_EXTRACT) || defined(POST_DOWN)
    c=0.;
    [unroll]for(int y=0;y<2;y++) [unroll]for(int x=0;x<2;x++){
        float3 v=tap(source,2*p+int2(x,y),end).rgb;
#ifdef POST_EXTRACT
        v=extract_color(v);
#else
        v*=1.+bloom.w*0.05;
#endif
        c+=v*0.25;
    }
#elif defined(POST_UP)
    c=lerp(c,smooth_rgb(lower,uv),0.35+0.6*bloom.w);
#elif defined(POST_FINISH)
    c=grade(c+bloom.x*smooth_rgb(lower,uv));
#elif defined(POST_GRADE)
    c=grade(c);
#endif
    result[p]=float4(clamp(c,0.,65504.),base.a);
}
