// Direction bins, diffuse galactic emission and lunar albedos share a
// single immutable image. Point spread is evaluated in raster pixels.
float3 rotate_sky(float3 d, float3 axis, float a) {
    float s,c;
    sincos(a,s,c);
    return d*c + cross(axis,d)*s + axis*(dot(axis,d)*(1.-c));
}

float4 atlas_texel(int2 p, int2 origin, int2 extent, bool wrap_x) {
    uint w,h;
    firmament.GetDimensions(w,h);
    if (wrap_x) p.x = (p.x + extent.x) % extent.x;
    int2 q = origin + clamp(p,int2(0,0),extent-1);
    return firmament.Load(int3(clamp(q,int2(0,0),int2(w,h)-1),0));
}
float4 atlas_sample(float2 uv, int2 origin, int2 extent, bool wrap_x) {
    float2 p = saturate(uv)*float2(extent)-0.5;
    int2 i = int2(floor(p));
    float2 t = frac(p);
    return lerp(lerp(atlas_texel(i,origin,extent,wrap_x),atlas_texel(i+int2(1,0),origin,extent,wrap_x),t.x),
                lerp(atlas_texel(i+int2(0,1),origin,extent,wrap_x),atlas_texel(i+1,origin,extent,wrap_x),t.x),t.y);
}

float3 previous_sky(float3 ray) {
    if (bodies[1].w<=0.) return ray;
    float3 d = normalize(ray);
    [unroll] for (int i=0;i<4;i++) {
        float4 m = bodies[4+4*i];
        if (m.w>0. && dot(d,m.xyz)>rsqrt(1.+m.w*m.w))
            return normalize(d-m.xyz+bodies[7+4*i].xyz);
    }
    return rotate_sky(ray,bodies[2].xyz,bodies[20].x);
}

// All indices are clamped, including when given a smaller fallback view.
float4 sky_record(uint offset, uint2 extent) {
    uint2 p=uint2(offset%2048u,offset/2048u);
    return firmament.Load(int3(min(p,extent-1u),0));
}
float3 point_stars(float3 local, float4 spin, float2 uv, float2 grid) {
    float3 a=abs(local);
    uint axis=a.x>=max(a.y,a.z) ? 0u : (a.y>=a.z ? 1u : 2u);
    float3 face=axis==0u ? local.xyz : (axis==1u ? local.yzx : local.zxy);
    float2 st=face.yz/max(abs(face.x),1.e-6);
    uint2 cell=min(uint2(saturate(st*0.5+0.5)*64.),63u);
    uint tile=axis+(face.x<0. ? 3u : 0u);
    uint2 extent;
    firmament.GetDimensions(extent.x,extent.y);
    uint4 header=uint4(0.5+255.*saturate(sky_record(1024u+cell.x+2048u*(tile*64u+cell.y),extent)));
    uint first=header.x+256u*header.y+65536u*header.z;
    float4 settings=bodies[3];
    float density=settings.w<0. ? -1.-settings.w : settings.w;
    float3 result=0.;
    // The CPU includes neighbours across all cube edges. Reproject the
    // actual centre rather than warping a lat-long image of a star.
    [loop] for(uint j=0u;j<min(header.w,24u);j++){
        uint address=1048576u+3u*(first+j);
        float4 xy=round(sky_record(address,extent)*255.);
        float2 pos=float2(cell)-0.5+(xy.xz+256.*xy.yw)*(2./65535.);
        float3 v=float3(face.x<0. ? -1. : 1.,pos/32.-1.);
        float3 star=axis==0u?v.xyz:(axis==1u?v.zxy:v.yzx);
        float3 world=rotate_sky(star,spin.xyz,spin.w);
        float3 clip=float3(dot(world,bodies[21].xyz),dot(world,bodies[22].xyz),dot(world,bodies[23].xyz));
        float2 delta=(0.5+0.5*clip.xy/max(clip.z,1.e-7)-uv)*grid;
        float r2=dot(delta,delta);
        if (r2>12.) continue;
        float4 rgb=sky_record(address+1u,extent);
        if(rgb.a>density) continue;
        float4 profile=sky_record(address+2u,extent);
        // Subpixel PSF with an integrated pixel footprint. Only bright
        // sources have a very faint, broader scattering wing.
        float sigma=0.30+0.52*profile.x;
        float3 flux=rgb.rgb*rgb.rgb*settings.x;
        float power=max(flux.x,max(flux.y,flux.z));
        float core=exp(-0.5*r2/(sigma*sigma));
        float wing=0.022*saturate(180.*power)*exp(-0.52*r2);
        float flicker=1.+settings.y*sin(settings.z+profile.y*6.283185)*(1.-0.8*abs(normalize(world).y));
        result+=flux*(core+wing)*flicker;
    }
    return result;
}

float3 celestial_background(float3 d, float mu, float2 pixel_uv, float2 grid) {
    float scale = bodies[1].w;
    if (scale<=0.) return incident.rgb*(32.*smoothstep(0.999978,0.999996,mu));
    float4 spin = bodies[2];
    float3 local = rotate_sky(d,spin.xyz,-spin.w);
    // Unresolved night emission above the scattering column. Keep an
    // achromatic, sub-code-value grain in dark SDR gradients. This stays
    // still on the sensor, independent of catalogue density or exposure.
    float2 pixel=floor(pixel_uv*grid);
    float grain=frac(52.982*frac(dot(pixel,float2(0.06711,0.005837))))-0.5;
    float night=1.-smoothstep(-0.309,-0.105,bodies[0].y);
    float3 result=float3(0.000100,0.000116,0.000145)*night*(1.+grain*0.15);
    if (bodies[3].x>0. && d.y>-0.001) {
        result+=point_stars(local,spin,pixel_uv,grid);
        if(bodies[3].w>=0.) {
            float2 uv = float2(0.5+atan2(local.x,-local.z)*0.15915494,0.5-asin(clamp(local.y,-1.,1.))*0.31830989);
            float3 band=atlas_sample(uv,int2(0,0),int2(1024,512),true).rgb;
            result+=band*band*(0.0025*bodies[3].x);
        }
    }
    float4 sun = bodies[0];
    float edge = max(0.00001,bodies[20].y);
    float chord = length(d-sun.xyz);
    result = lerp(result,bodies[1].rgb,1.-smoothstep(sun.w-edge,sun.w+edge,chord));
    // Author order is far to near. Even the unlit limb obscures stars.
    [unroll] for(int i=0;i<4;i++) {
        float4 m = bodies[4+4*i];
        float facing = dot(m.xyz,d);
        if (m.w<=0. || facing<=0. || length(d-m.xyz)>m.w+edge) continue;
        float3 right = normalize(cross(m.xyz,abs(m.y)<0.9999 ? float3(0,1,0) : float3(0,0,1)));
        float3 up = cross(right,m.xyz);
        float2 xy = float2(dot(d,right),dot(d,up))/max(facing*m.w,1.e-7);
        float3 n = float3(xy,sqrt(saturate(1.-dot(xy,xy))));
        float4 surface = bodies[5+4*i];
        float4 light = bodies[6+4*i];
        float s,c;
        sincos(surface.w,s,c);
        float2 tex = float2(dot(xy,float2(c,s)),dot(xy,float2(s,-c)))*0.5+0.5;
        float3 albedo = atlas_sample(tex,int2(i*512,1536),int2(512,512),false).rgb;
        float coverage = 1.-smoothstep(m.w-edge,m.w+edge,length(xy)*m.w);
        result = lerp(result,surface.rgb*albedo*saturate(dot(n,light.xyz)),coverage);
    }
    return min(65504.,result*scale)*smoothstep(-edge,edge,d.y);
}
