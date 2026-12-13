// Reconstruct from the actual jittered clip transform. Each rigid skin segment
// supplies its current inverse affine map and its previous world placement.
cbuffer View : register(b0, space0) {
    float4 inverse_clip[4];
    float4 old_clip[4];
    float4 aerosol; // single-scattering albedo, extinction at the eye (1/m)
    float4 options; // history, region count, aerosol scale height (0 disables air), molecular density
    float4 regions[224]; // 32 * (bounding sphere + 3 current inverse + 3 previous rows)
    float4 slab; // base, top, coverage, extinction
    float4 sun_wind_x;
    float4 light_wind_z;
    float4 eye;
    float4 incident; // upper-atmosphere sunlight / pi
    float4 diffuse;  // diffuse daylight / pi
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

float density(float3 p, bool shadow) {
    float profile = saturate(min(p.y*6,(1-p.y)*2.5));
    float3 q = octave(p);
    float3 r = octave(q);
    float n = 0.47*field(p) + 0.26*field(q) + 0.15*field(r);
    // The two lighting taps only need low-frequency occlusion.
    if (shadow) n += 0.06;
    else {
        float3 s = octave(r);
        n += 0.08*field(s) + 0.04*field(octave(s));
    }
    return profile * saturate((n + slab.z - 1.07 - 0.20*(1-profile))*6.4);
}

// Integral of exp(-y/H) relative to the density at the eye. The horizontal
// limit is exactly the path length. Bound extrapolation below the valley.
float columnLength(float distance_m, float rise, float height) {
    float x = max(rise / max(height, 1.), -8.);
    if (abs(x) < 0.001) return distance_m*(1.-0.5*x);
    return distance_m*(1.-exp(-x))/x;
}

struct Air {
    float3 molecular;
    float3 mist;
};

Air daylight(float mu) {
    // Rayleigh and Henyey-Greenstein, both multiplied by pi because the
    // shared scene illuminance was divided by pi on the host.
    float rayleigh = (3./16.)*(1.+mu*mu);
    const float g = 0.83;
    float inv = rsqrt(1.+g*g-2.*g*mu);
    float mie = 0.25*(1.-g*g)*inv*inv*inv;
    Air air;
    air.molecular = incident.rgb*rayleigh + diffuse.rgb;
    air.mist = aerosol.rgb*(light_wind_z.rgb*mie + diffuse.rgb);
    return air;
}

// Approximate two ordered layers: thin local aerosols in front of the
// molecular column. In each layer L = source*(1-T) + background*T.
// Use the same transfer for depth hits, the open sky and cloud radiance.
float3 aerial(Air air, float3 background, float elevation, float distance_m, bool sky) {
    if (options.z<=0) return background;
    float molecules, particles;
    if (sky) {
        // Limit the grazing air mass to approximate planetary curvature.
        float up = max(elevation,0.);
        molecules = 8000.*rsqrt(up*up+0.001);
        particles = options.z*rsqrt(up*up+0.000016);
    } else {
        float rise = distance_m*elevation;
        molecules = columnLength(distance_m,rise,8000.);
        particles = columnLength(distance_m,rise,options.z);
    }
    float3 beta = float3(5.80,13.56,33.13)*1.e-6;
    float3 tr = exp(-beta*(options.w*molecules));
    float tm = exp(-aerosol.w*particles);
    return lerp(air.mist,lerp(air.molecular,background,tr),tm);
}

float3 clouds(float3 color, Air air, float3 dir, float limit, float mu, float2 pixel) {
    if (slab.w<=0 || slab.z<=0 || limit<0.001) return color;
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
    float step_m = (hi-lo)/12;
    float phase = eye.w<0 ? 0.5 : frac(52.982 * frac(dot(pixel,float2(0.06711,0.005837)))+eye.w);
    float3 origin = eye.xyz - float3(sun_wind_x.w,slab.x,light_wind_z.w);
    float3 scale = float3(0.93,1,0.93)/thickness;
    float3 sun_step = sun_wind_x.xyz * (0.26*thickness) * scale;
    float through = 1;
    float lit = 0;
    float moment = 0;
    [loop]
    for (int i=0; i<12; ++i) {
        float distance_m = lo+(i+phase)*step_m;
        float3 p = (origin+dir*distance_m)*scale;
        float mass = density(p,false);
        if (mass>0) {
            float shade = density(p+sun_step,true)+density(p+2*sun_step,true);
            float direct = exp(-(shade + 0.33*mass) * (0.32*thickness) * slab.w);
            float transmit = exp(-mass*step_m*slab.w);
            float weight = through*(1-transmit);
            moment += weight*distance_m;
            lit += weight*direct;
            through *= transmit;
            if (through<0.008) break;
        }
    }
    float opacity = 1.-through;
    if (opacity<0.0001) return color;
    float rim = 1.+0.45*pow(saturate(mu),10);
    float3 radiance = diffuse.rgb*0.67 + light_wind_z.rgb*(0.93*rim*lit/opacity);
    // One transfer at opacity-weighted depth, not one per march step.
    float3 cloud = aerial(air,radiance,dir.y,moment/opacity,false);
    return lerp(color,cloud,opacity);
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
    bool sky = options.z>0 && d>=1.;
    // Homogeneous direction stays well conditioned even at an infinite far plane.
    float3 ray = pos.xyz-eye.xyz*pos.w;
    if (sky) old = float4(ray,0.);
    float4 previous=old_clip[0]*old.x+old_clip[1]*old.y+old_clip[2]*old.z+old_clip[3]*old.w;
    float2 delta=(previous.xy/max(previous.w,0.0001)-clip)*float2(w,h)*0.5;
    bool use_history=options.x>0.5 && previous.w>0 && all(abs(delta)<65504.)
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
        if (sky) {
            // Soft edge on a small, HDR-limited solar disc.
            color = incident.rgb*(32.*smoothstep(0.999978,0.999996,mu));
        }
        color = aerial(air,color,dir.y,distance_m,sky);
        color = clouds(color,air,dir,distance_m,mu,float2(p));
    }
    atmosphere[p]=float4(min(color,65504.),1);
}
