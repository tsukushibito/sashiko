// Reconstruct from the actual jittered clip transform. Each rigid skin segment
// supplies its current inverse affine map and its previous world placement.
#define CELESTIAL_VIEW
#include "temporal_view.hlsli"
Texture2D<float4> firmament : register(t4, space0);
#include "celestial.hlsli"
Texture2D<float4> scene : register(t2, space0);
Texture2D<float4> meadow : register(t5, space0);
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

#include "aerial.hlsli"
// Cloud RGB is already weighted by opacity. Filter it and transmission
// together, rejecting samples across depth discontinuities. The full-size
// depth test also protects thin silhouettes missed by the coarse grid.
Texture2D<float4> cloud_map : register(t3, space0);

float3 composite_cloud(float3 color, uint2 p, float d, float distance_m, float rise,
                       uint2 depth_size) {
    if (slab.w<=0 || slab.z+rain_band.w<=0) return color;
    float end_y = eye.y + rise * distance_m;
    if (max(end_y,eye.y)<=slab.x || min(end_y,eye.y)>=slab.y) return color;
    uint cw,ch,levels;
    cloud_map.GetDimensions(0,cw,ch,levels);
    // Symmetric 3-tap reconstruction per axis. The weights are mirrored
    // for the other pixel in the footprint, so all four phases have the
    // same variance and no phase reproduces a single noisy march sample.
    float2 phase = float2(p & 1u) * 2. - 1.;
    float4 sum = 0;
    float weight = 0;
    // Device depth is affine in reciprocal view distance. Treat very distant
    // geometry as sky for this filter; geometry before the slab already exited.
    float scale = rcp(max(1.-d,0.0001));
    [unroll]
    for (int i=0;i<9;i++) {
        int2 tap = int2(i%3,i/3)-1;
        uint2 q = uint2(clamp(int2(p/2)+tap,int2(0,0),int2(cw,ch)-1));
        float2 w = 0.5 - 0.25*abs(float2(tap)) + 0.125*float2(tap)*phase;
        float other = depth_map.Load(int3(min(2*q,depth_size-1),0));
        float diff = (d-other)*scale;
        float k = w.x*w.y / (1.+64.*diff*diff);
        sum += k * cloud_map.Load(int3(q,0));
        weight += k;
    }
    // A missing guide must not project background clouds onto a foreground edge.
    float4 layer = sum / max(weight,0.02);
    return color*(1.-layer.a)+layer.rgb;
}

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
    // The uncovered backdrop also needs rotation-only motion when
    // supplied by a physical film or environment instead of the atmosphere.
    bool sky = d>=1.;
    // Homogeneous direction stays well conditioned even at an infinite far plane.
    float3 ray = pos.xyz-eye.xyz*pos.w;
    if (sky) old = float4(previous_sky(ray),0.);
    float4 previous=old_clip[0]*old.x+old_clip[1]*old.y+old_clip[2]*old.z+old_clip[3]*old.w;
    float2 delta=(previous.xy/max(previous.w,0.0001)-clip)*float2(w,h)*0.5;
    // Optional split meadow surface, before the equal-depth water and
    // rigid-object overrides. Its negative tail holds projected bend only.
    if (bodies[23].w > 0. && !sky && z < 24.) {
        uint mw,mh;
        meadow.GetDimensions(mw,mh);
        float motion = meadow.Load(int3(min(p,uint2(mw,mh)-1),0)).w;
        if (motion < 0.) {
            uint code = f32tof16(-motion) - 0x1000u;
            float2 v = (float2(code & 127u, (code >> 7u) & 127u) - 63.) / 512.;
            delta += v * abs(v) * float2(w,h);
        }
    }
    bool use_history=options.x>0. && previous.w>0 && all(abs(delta)<65504.)
        && (sky || (d<1 && previous.z>=0 && previous.z<=previous.w));
    // A distinct far-depth sentinel permits rotation-only sky reprojection.
    float prior = sky ? 65504. : min(previous.w,65504.);
    velocity[p]=float4(use_history?delta:float2(0,0),use_history?prior:0,sky?65504.:z);
    if (options.z>0 || slab.w>0) {
        float len = max(length(ray),1.e-6);
        float3 dir = ray/len;
        float mu = clamp(dot(dir,sun_wind_x.xyz),-1.,1.);
        Air air = daylight(mu);
        float distance_m = sky ? 65504. : len*z;
        if (sky && options.z>0.) {
            // Soft edge on a small, HDR-limited solar disc.
            color = celestial_background(dir,mu,uv,float2(w,h));
        }
        color = aerial(air,color,dir.y,distance_m,sky);
        color = composite_cloud(color,p,d,distance_m,dir.y,uint2(dw,dh));
    }
    atmosphere[p]=float4(min(color,65504.),options.x>0 ? options.x : 1.);
}
