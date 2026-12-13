// One writer per pixel. Every gather clamps to the extent of its own level.
cbuffer CameraPost : register(b0,space0) {
    float4 bloom; // intensity, threshold, knee, spread
    float4 tone;  // saturation, contrast
    float4 balance;
    float4 lift;
    float4 power_rgb;
    float4 gain;
    float4 effect[10];
};
Texture2D<float4> source : register(t1,space0);
#ifdef POST_HORIZON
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
#if defined(POST_HORIZON) || defined(POST_OCCLUDE)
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
float4 horizon(int2 pixel){
    int2 size=depth_size();
    int2 q=min(pixel*2+1,size-1);
    float4 center=world_at(q,size);
    float3 N=tap(source,q,extent_of(source)-1).xyz;
    if(center.w>=65504.||dot(N,N)<0.1)return float4(1.,center.w,0.,0.);
    float3 V=normalize(effect[9].xyz-center.xyz);
    float radius=clamp(effect[0].y*size.y*effect[9].w/center.w,2.,48.);
    float visibility=0.;
    int slices=effect[0].w>0.?4:2;
    int steps=effect[0].w>0.?5:3;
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
        for(int j=1;j<=steps;j++){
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
#endif
[numthreads(8,8,1)]
void main(uint3 id:SV_DispatchThreadID){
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
        int2 lowEnd=extent_of(occlusion)-1;
        [unroll]for(int j=-1;j<=1;j++) [unroll]for(int i=-1;i<=1;i++){
            int2 q=clamp(p/2+int2(i,j),0,lowEnd);
            float2 sample_ao=tap(occlusion,q,lowEnd).rg;
            float3 normal=tap(normals,q*2+1,extent_of(normals)-1).xyz;
            float w0=saturate(dot(normal,n));
            float2 delta=float2(q*2+1-p);
            float wt=w0*w0*exp2(-abs(z-sample_ao.y)*32./max(1.,z*0.1)-0.23*dot(delta,delta));
            sum+=wt*sample_ao.x; weight+=wt;
        }
        float ao=weight>0.0001?sum/weight:1.;
        // Material AO is already present. Only add missing occlusion.
        c-=bounce.rgb*saturate((bounce.w-ao)*effect[0].x/max(bounce.w,0.001));
    }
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
