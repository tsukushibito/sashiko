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
[numthreads(8,8,1)]
void main(uint3 id:SV_DispatchThreadID){
    uint w,h;result.GetDimensions(w,h);
    if(id.x>=w||id.y>=h)return;
    int2 p=int2(id.xy),end=extent_of(source)-1;
    float2 uv=(float2(p)+0.5)/float2(w,h);
    float4 base=tap(source,p,end);
    float3 c=base.rgb;
#if defined(POST_EXTRACT) || defined(POST_DOWN)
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
