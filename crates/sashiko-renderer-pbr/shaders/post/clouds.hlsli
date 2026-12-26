#include "environment.hlsli"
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

float density(float3 p, float coverage, bool shadow) {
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
    return profile * saturate((n + coverage - 1.07 - 0.20*(1-profile))*6.4);
}


float3 clouds(float3 color, Air air, float3 dir, float limit, float mu, float2 pixel,
              out float transmission) {
    transmission = 1.;
    if (slab.w<=0 || slab.z+rain_band.w<=0 || limit<0.001) return color;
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
    // Decorrelate adjacent ray starts from the projection sequence.
    // A fixed diagonal screen gradient survives averaging at 2x upscaling.
    uint2 key = uint2(pixel);
    float rotation = lattice(key.x + key.y * 65537u).x;
#ifdef SKY_REFLECTION
    // The reflection probe has no temporal accumulation. Move the density
    // field with the wind, keeping quadrature positions stable between frames.
    float phase = 0.5;
#elif defined(FROXEL_COMPOSITE)
    // The fog history does not filter the separately composed clouds.
    float phase = fog_frame.y>0. ? frac(rotation+eye.w) : 0.5;
#else
    float phase = eye.w<0 ? 0.5 : frac(rotation+eye.w);
#endif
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
        float coverage = front_coverage(slab.z,rain_band,eye.xz+dir.xz*distance_m);
        float mass = density(p,coverage,false);
        if (mass>0) {
            float shade = density(p+sun_step,coverage,true)+density(p+2*sun_step,coverage,true);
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
#ifdef FROXEL_COMPOSITE
    float3 cloud = fog_composite_at(air,radiance,dir,moment/opacity,false,pixel);
#else
    float3 cloud = aerial(air,radiance,dir.y,moment/opacity,false);
#endif
    transmission = through;
    return lerp(color,cloud,opacity);
}
