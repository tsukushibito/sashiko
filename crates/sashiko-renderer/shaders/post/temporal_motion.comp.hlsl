// Reconstruct from the actual jittered clip transform. Each rigid skin segment
// supplies its current inverse affine map and its previous world placement.
cbuffer View : register(b0, space0) {
    float4 inverse_clip[4];
    float4 old_clip[4];
    float4 haze;
    float4 options; // history valid, motion volume count, reserved
    float4 regions[224]; // 32 * (bounding sphere + 3 current inverse + 3 previous rows)
};
Texture2D<float> depth_map : register(t1, space0);
Texture2D<float4> scene : register(t2, space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> velocity : register(u0, space1);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> atmosphere : register(u1, space1);

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint w,h,aw,ah,dw,dh,sw,sh,levels;
    velocity.GetDimensions(w,h);
    atmosphere.GetDimensions(aw,ah);
    if (id.x >= min(w,aw) || id.y >= min(h,ah)) return;
    depth_map.GetDimensions(0,dw,dh,levels);
    scene.GetDimensions(0,sw,sh,levels);
    uint2 p=id.xy;
    float d=depth_map.Load(int3(min(p,uint2(dw,dh)-1),0));
    float3 color=scene.Load(int3(min(p,uint2(sw,sh)-1),0)).rgb;
    float2 uv=(float2(p)+0.5)/float2(w,h);
    float2 clip=uv*2.0-1.0;
    float4 pos=inverse_clip[0]*clip.x+inverse_clip[1]*clip.y+inverse_clip[2]*d+inverse_clip[3];
    float z=rcp(max(pos.w,0.0000153));
    float4 current=float4(pos.xyz*z,1);
    float4 old=current;
    float best=0.16;
    if (z < 85.0) {
        for (uint k=0;k<32;k++) {
            if (float(k)>=options.y) break;
            uint i=k*7;
            float4 sphere=regions[i];
            float3 offset=current.xyz-sphere.xyz;
            if (dot(offset,offset)>sphere.w) continue;
            float4 q=float4(dot(regions[i+1],current),dot(regions[i+2],current),dot(regions[i+3],current),1);
            float error=abs(length(q.xyz)-1.0);
            if (error<best) {
                best=error;
                old=float4(dot(regions[i+4],q),dot(regions[i+5],q),dot(regions[i+6],q),1);
            }
        }
    }
    float4 previous=old_clip[0]*old.x+old_clip[1]*old.y+old_clip[2]*old.z+old_clip[3];
    float2 delta=(previous.xy/max(previous.w,0.0001)-clip)*float2(w,h)*0.5;
    bool use_history=options.x>0.5 && d<1 && previous.w>0 && previous.z>=0 && previous.z<=previous.w && all(abs(delta)<65504.);
    velocity[p]=float4(use_history?delta:float2(0,0),use_history?min(previous.w,65504.):0,z);
    // The sky dome already contains aerial perspective.
    float fog=(1-exp(-max(0,z-9)*haze.w))*(1-smoothstep(460,620,z));
    atmosphere[p]=float4(lerp(color,haze.rgb,fog),1);
}
