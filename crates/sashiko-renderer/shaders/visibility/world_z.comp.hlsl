// Two levels of farthest scene depth. Store 1-z to retain precision near the horizon.
#ifdef REDUCE
Texture2D<float4> src : register(t0);
#else
Texture2D<float> src : register(t0);
#endif
#ifdef __spirv__
[[vk::image_format("rgba16f")]] [[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> dst : register(u0, space1);
[numthreads(8,8,1)]
void main(uint2 p : SV_DispatchThreadID) {
    uint w,h;
    dst.GetDimensions(w,h);
    if (any(p>=uint2(w,h))) return;
    src.GetDimensions(w,h);
    float farthest=1.;
    [unroll] for(uint y=0;y<4;y++) [unroll] for(uint x=0;x<4;x++) {
        uint2 q=min(4*p+uint2(x,y),uint2(w,h)-1);
#ifdef REDUCE
        float z=src.Load(int3(q,0)).x;
#else
        float z=1.-src.Load(int3(q,0));
#endif
        farthest=min(farthest,z);
    }
    dst[p]=float4(farthest,0,0,1);
}
