// Reconstruct from the actual jittered clip transform. Each rigid skin segment
// supplies its current inverse affine map and its previous world placement.
cbuffer View : register(b0, space0) {
    float4 inverse_clip[4];
    float4 old_clip[4];
    float4 haze;
    float4 options; // history valid, motion volume count, reserved
    float4 regions[224]; // 32 * (bounding sphere + 3 current inverse + 3 previous rows)
    float4 slab; // base, top, coverage, extinction
    float4 sun_wind_x;
    float4 light_wind_z;
    float4 eye;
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

// Eight lattice values per octave. Shared corners keep the volume continuous
// across world cells, including negative coordinates.
float4 lattice(uint4 n) {
    // Hash identical integer corners identically on either side of a face.
    n ^= n >> 16;
    n *= 0x7feb352du;
    n ^= n >> 15;
    n *= 0x846ca68bu;
    n ^= n >> 16;
    return float4(n >> 8) * (1.0/16777216.0);
}

float field(float3 p) {
    float3 a = floor(p);
    float3 t = frac(p);
    t = t*t*(3-2*t);
    uint3 k = asuint(int3(a));
    uint4 n = k.x + k.y * 65537u + k.z * 195913u + uint4(0,1,65537,65538);
    float4 v = lerp(lattice(n),lattice(n+195913u),t.z);
    float2 h = lerp(v.xy,v.zw,t.y);
    return lerp(h.x,h.y,t.x);
}

// Rotate successive octaves to break up grid-aligned silhouettes.
float3 octave(float3 p) {
    return float3(0.8*p.x+0.6*p.z, p.y, 0.8*p.z-0.6*p.x)*2.19 + float3(5.1,8.7,13.5);
}

float density(float3 p) {
    float profile = saturate(min(p.y*6,(1-p.y)*2.5));
    float3 q = octave(p);
    float3 r = octave(q);
    float3 s = octave(r);
    float n = 0.47*field(p) + 0.26*field(q) + 0.15*field(r) + 0.08*field(s) + 0.04*field(octave(s));
    return profile * saturate((n + slab.z - 1.07 - 0.20*(1-profile))*6.4);
}

float3 clouds(float3 color, float3 ray, float2 pixel) {
    float limit = length(ray);
    if (slab.w<=0 || slab.z<=0 || limit<0.001) return color;
    float3 dir = ray/limit;
    float lo = 0;
    float hi = limit;
    if (abs(dir.y)<0.000001) {
        if (eye.y<=slab.x || eye.y>=slab.y) return color;
    } else {
        float2 bounds = (slab.xy-eye.y)/dir.y;
        lo = max(lo,min(bounds.x,bounds.y));
        hi = min(hi,max(bounds.x,bounds.y));
    }
    if (hi<=lo) return color;
    float thickness = slab.y-slab.x;
    float step_m = (hi-lo)/16;
    float phase = frac(52.982 * frac(dot(pixel,float2(0.06711,0.005837)))+eye.w);
    float3 origin = eye.xyz - float3(sun_wind_x.w,slab.x,light_wind_z.w);
    float3 scale = float3(0.93,1,0.93)/thickness;
    float3 sun_step = sun_wind_x.xyz * (0.26*thickness) * scale;
    float through = 1;
    float3 sum = 0;
    float rim = pow(saturate(dot(dir,sun_wind_x.xyz)),10);
    [loop]
    for (int i=0; i<16; ++i) {
        float3 p = (origin+dir*(lo+(i+phase)*step_m))*scale;
        float mass = density(p);
        if (mass>0) {
            float shade = density(p+sun_step)+density(p+2*sun_step);
            float direct = exp(-(shade + 0.33*mass) * (0.32*thickness) * slab.w);
            float3 light = lerp(float3(0.22,0.32,0.48),1.0,direct)*(1+0.45*rim);
            float transmit = exp(-mass*step_m*slab.w);
            sum += through*(1-transmit)*light;
            through *= transmit;
            if (through<0.008) break;
        }
    }
    return min(65504.,color*through+sum*light_wind_z.rgb);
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
    float4 previous=old_clip[0]*old.x+old_clip[1]*old.y+old_clip[2]*old.z+old_clip[3];
    float2 delta=(previous.xy/max(previous.w,0.0001)-clip)*float2(w,h)*0.5;
    bool use_history=options.x>0.5 && d<1 && previous.w>0 && previous.z>=0 && previous.z<=previous.w && all(abs(delta)<65504.);
    velocity[p]=float4(use_history?delta:float2(0,0),use_history?min(previous.w,65504.):0,z);
    // The sky dome already contains aerial perspective.
    float fog=(1-exp(-max(0,z-9)*haze.w))*(1-smoothstep(460,620,z));
    atmosphere[p]=float4(clouds(lerp(color,haze.rgb,fog),current.xyz-eye.xyz,float2(p)),1);
}
