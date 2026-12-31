#define CELESTIAL_VIEW
#include "froxel_grid.hlsli"
#include "aerial.hlsli"
#include "raster_abi.hlsli"
ConstantBuffer<CameraData> camera : register(b1);
#define WATER_VIEW b2
#include "water_view.hlsli"

Texture2D<float4> bed_color : register(t3);
Texture2D<float> bed_z : register(t4);
Texture2D<float4> surface_info : register(t5);
Texture2D<float> water_z : register(t6);
Texture2D<float4> shoreline : register(t7);
Texture2D<float4> land : register(t8);
Texture2D<float4> disturbance : register(t9);
Texture2D<float4> upper_sky : register(t10);
Texture2D<float4> depth_bounds : register(t11);
Texture2D<float4> soil_state : register(t12);
Texture2D<float> sun_atlas : register(t13);
Texture2D<float4> sun_pages : register(t14);
SamplerState linear_clamp : register(s15);
SamplerState azimuth_wrap : register(s16);
SamplerComparisonState shadow_compare : register(s17);
Texture2D<float4> near_bank : register(t18);
Texture2D<float4> outer_bank : register(t19);
Texture2D<float4> bank_chart : register(t20);
Texture2D<float4> grains : register(t21);
SamplerState tiling : register(s22);
Texture2D<float4> sun_heights : register(t23);
#ifdef SASHIKO_QUALITY
Texture2D<float4> opaque_token : register(t24);
Texture2D<float4> opaque_sun : register(t25);
#endif

#include "interface.hlsli"
#include "shadow.hlsli"
#include "transport.hlsli"
#include "waves.hlsli"
#include "wetness.hlsli"

struct Output {
    float4 hdr : SV_Target0;
    float4 reactive : SV_Target1;
#ifdef SASHIKO_QUALITY
    float4 token : SV_Target2;
    float4 sun : SV_Target3;
#endif
    float z : SV_Depth;
};

float glint(float3 eye_vector,float3 n,float3 light,float radius,float roughness) {
    if(light.y<=0. || dot(light,n)<=0.)return 0.;
    float3 h=normalize(eye_vector+light);
    float v=max(dot(eye_vector,n),0.001);
    float l=max(dot(light,n),0.001);
    float a2=max(0.000018,pow(roughness,4.)+0.25*radius*radius);
    float q=saturate(dot(h,n));
    float d=(a2-1.)*q*q+1.;
    float visibility=0.5/(l*sqrt(v*v*(1.-a2)+a2)+v*sqrt(l*l*(1.-a2)+a2));
    return min(a2*l*visibility/(d*d),96.);
}

float3 reflection(float3 p,float3 v,float3 ray,Ripples w,float visibility,float d,uint2 size) {
    float4 screen=0.;
    if(optical_flags.x>0.)screen=reflection_hit(p,ray,d,size);
    float sky_visibility=0.;
    float3 base=screen.rgb;
    if(screen.w<0.999) {
        float3 environment=reflected_environment(p,ray,d,sky_visibility);
        base=lerp(environment,screen.rgb,screen.w);
    }
    // The shadowed key light can be the sun or a primary moon. Match
    // its disc once. Secondary moons still use sky/terrain visibility.
    float radius=bodies[0].w;
    [unroll]for(uint i=0;i<4u;++i) {
        float4 moon=bodies[4u+4u*i];
        if(moon.w<=0. || moon.y<=0.)continue;
        if(bodies[0].y<0. && dot(moon.xyz,sun_wind_x.xyz)>0.999999){
            radius=moon.w;
            continue;
        }
        float3 flux=bodies[5u+4u*i].rgb*bodies[1].w*(moon.w*moon.w*bodies[6u+4u*i].w);
        base+=flux*(0.43*sky_visibility*(1.-screen.w)*glint(v,w.normal,moon.xyz,moon.w,w.roughness));
    }
    float direct=glint(v,w.normal,sun_wind_x.xyz,radius,w.roughness);
    return base+light_wind_z.rgb*direct*visibility;
}

Output main(float4 position : SV_Position) {
    uint2 size;
    bed_z.GetDimensions(size.x,size.y);
    int3 at=int3(min(uint2(position.xy),size-1),0);
    float2 uv=position.xy/size;
    float z=bed_z.Load(at);
    float surface=water_z.Load(at);
    float4 layer=surface_info.Load(at);
    bool water=surface<z && layer.z>0.;
    float3 delta=fog_ray(uv);
    float3 v=-normalize(delta);
    float distance_m=length(delta)*view_depth(min(surface,z));
    float3 relative=-v*distance_m;
    float3 p=eye.xyz+relative;
    float strain=min(2.,(length(ddx(layer.xy))+length(ddy(layer.xy)))*5.);
    // Differentiate before adding the eye, to retain the submillimetre
    // differences used by the normal when the origin is kilometres away.
    float3 dx=ddx(relative),dy=ddy(relative);
    // The depth-only sheet extends underneath visible boulders. Take
    // derivatives before branching, through the contact on the same plane.
    float2 free_xz=delta.xz*view_depth(surface);
    float2 free_dx=ddx(free_xz),free_dy=ddy(free_xz);
    float gap_z=view_depth(z)-view_depth(surface);
    float gap=gap_z*length(delta);
    float3 intersection=float3(gap,ddx(gap),ddy(gap));
    float footprint=min(1.,max(length(dx),length(dy)));
    float3 geometric=cross(dx,dy);
    float texel_size=sqrt(length(geometric));
    geometric*=rsqrt(max(dot(geometric,geometric),1e-24));
    Output o;
    o.z=water ? surface:z;
    o.reactive=0.;
    o.hdr=bed_color.Load(at);
#ifdef SASHIKO_QUALITY
    o.token=opaque_token.Load(at);
    o.sun=opaque_sun.Load(at);
#endif
    int debug=(int)inspection.z;
    float scale=max(dot(diffuse.rgb+0.2*light_wind_z.rgb,float3(0.2126,0.7152,0.0722)),0.00001);
    if(debug==8 && z<1.){
        float2 cell=(p.xz-patch_time.xy)*patch_time.z+0.5;
        float4 probe=shoreline.SampleLevel(linear_clamp,cell,0.);
        float4 rim=outer_bank.SampleLevel(linear_clamp,cell,0.);
        float head=p.y-inspection.w-rim.x/max(rim.y,0.00001);
        float3 signal=float3(saturate(head*5.)*step(0.001,rim.y),saturate(2.*rim.y),probe.y);
        o.hdr=float4(signal*scale,1.);
        return o;
    }
    if(!water){
        if(z>=1.){
            if(debug==9)o.hdr.rgb=0.;
            return o;
        }
        if(distance_m<12. || debug!=0){
            Margin bank=capillary(p,distance_m);
            float2 wash=0.;
            if(distance_m<7.7 && layer.w<0. && layer.z>0.02) {
                wash=rock_film(p,distance_m);
                bank.dark=max(bank.dark,wash.x*lerp(0.36,0.15,saturate(weather.z/24.)));
                bank.sheen=max(bank.sheen,wash.y*0.39);
                bank.film=max(bank.film,wash.y);
                bank.saturation=max(bank.saturation,wash.x);
            }
            if(debug==9){
                o.hdr.rgb=float3(wash.x,0.,0.)*scale;
                return o;
            }
            // Thin-film reflectance only. No fake free surface on dry slopes.
            o.hdr.rgb*=1.-bank.dark*float3(0.66,0.705,0.742);
            if(bank.sheen>0.001){
                float fresnel=0.0204+0.9796*pow(saturate(1.-abs(dot(geometric,v))),5.);
                float3 ray=reflect(-v,geometric);
                float3 sky=upper_sky.SampleLevel(azimuth_wrap,sky_uv(ray),0.).rgb;
                float3 incoming=lerp(diffuse.rgb*0.25,sky,smoothstep(-0.07,0.24,ray.y));
                o.hdr.rgb+=incoming*(bank.sheen*min(fresnel,0.33)*0.75);
            }
            if(debug!=0){
                float value=debug==2?bank.saturation:(debug==3?bank.film:0.);
                o.hdr.rgb=lerp(o.hdr.rgb*0.06,float3(0.085,0.52,0.72)*scale,value);
            }
        }
        return o;
    }
    bool river=layer.w<0.;
    float mud=saturate(river ? weather.w : layer.w);
    float visibility=surface_visibility(p);
#ifdef SASHIKO_QUALITY
    uint id=uint(river?inspection.x:inspection.y);
    o.token=float4(uint4(id,id>>8,id>>16,id>>24)&255u)/255.;
    o.sun=quality_sun;
#endif
    // At oblique angles a pixel spans several waves in only one direction.
    // Retain the resolved transverse detail. Depth edges keep the full filter.
    float span=river ? min(footprint,max(footprint*0.19,1.14*texel_size)):footprint;
    float3 contact=0.;
    if(river && distance_m<8. && layer.z>0.019 && gap<0.14)
        contact=solid_contact(intersection,free_dx,free_dy,layer.xy,distance_m,uv,size);
    Ripples w=ripples(p,layer,distance_m,span,strain,contact.z);
    float2 curl=contact.xy*(1.-saturate(w.froth));
    // A sloping rapid reflects across its free surface. Use derivatives
    // only inside a continuous face. Never take the bank as the wave slope.
    if(river) {
        float2 incline=abs(geometric.y)>0.90 ? geometric.xz/geometric.y : float2(0.,0.);
        incline*=smoothstep(0.90,0.97,abs(geometric.y))*smoothstep(0.02,0.09,layer.z);
        incline=stream_slope(p.xz,incline,layer.z,distance_m);
        w.normal=normalize(w.normal+float3(incline.x+curl.x,0.,incline.y+curl.y));
    }
    if(debug==9){
        o.hdr.rgb=float3(0.,saturate(length(curl)/0.61),saturate(w.froth))*scale;
        return o;
    }
    float3 n=w.normal;
    float3 bent;
    float f=dielectric(-v,n,absorption.w,bent);
    float path;
    float2 bed_xz;
    float3 bottom=through_water(p,bent,-v,uv,layer.z,distance_m,size,gap_z,path,bed_xz);
    float3 sigma_s=scattering.xyz+silt_s.xyz*mud;
    float3 sigma_t=extinction(absorption.xyz,scattering.xyz,silt_a.xyz,silt_s.xyz,mud);
    float3 trans=beer(sigma_t,path);
    // The bed ray can hit a submerged boulder or a higher gravel bar
    // before the terrain. Trace the light to that same depth. The slope
    // limit matches the depth-to-distance conversion in through_water.
    float object_depth=path*max(0.22,-bent.y);
    // Incident sunlight also traverses the surface before reaching the bed.
    float sun_y=saturate(sun_wind_x.y);
    float lighting_depth=object_depth*rsqrt(max(1.-(1.-sun_y*sun_y)/(absorption.w*absorption.w),0.01));
    float3 incoming=beer(sigma_t,lighting_depth);
    float sun_strength=visibility*sun_y*(1.-smoothstep(0.32,0.94,slab.z));
    float focus=saturate(object_depth*15.)*(1.-smoothstep(0.48,1.7,object_depth))*(1.-mud);
    float caustic=clamp(w.convergence*object_depth*0.35,-0.19,0.32)*focus*sun_strength;
    if(river && sun_strength>0. && footprint<0.065 && focus>0.) {
        float2 source=bed_xz+sun_wind_x.xz*(lighting_depth/absorption.w);
        caustic+=bed_focus(source,layer.xy,object_depth,footprint)*focus*sun_strength*min(1.,scattering.w);
    }
    bottom*=incoming*(0.98+caustic);
    float3 ambient=diffuse.rgb+light_wind_z.rgb*(0.24*sun_y*visibility);
    float3 scatter=ambient*(1.-trans)*sigma_s/max(sigma_t,0.00001)*0.31;
    float3 reflected=reflection(p,v,reflect(-v,n),w,visibility,distance_m,size);
    // The bed pass estimates outgoing diffuse radiance for the incident
    // irradiance. Correct the water-to-air leg only. The reflected scene
    // and bubbles on the surface are both seen from air.
    float3 color=(bottom*trans+scatter)*leaving_transmission(absorption.w,f)+reflected*f;
    color=lerp(color,ambient*0.83,saturate(w.froth));
    // The opaque geometry and static bed keep their camera vectors. Shorten
    // history where a moving crest exposes another part of the reflection.
    float activity=saturate(0.36*length(layer.xy)+2.1*length(n.xz)+w.froth);
    float confidence_loss=(0.072+0.30*activity+0.22*w.froth)*
        (1.-smoothstep(0.035,0.16,span))*smoothstep(0.004,0.070,layer.z);
    if(debug==0 && river)o.reactive.x=saturate(confidence_loss*scattering.w);
    // A wet grain can interrupt a millimetre film at the waterline.
    if(layer.z<0.012 && distance_m<16.){
        float4 chart=substrate.w>0. ? bank_chart.SampleLevel(linear_clamp,land_uv(p).xy,0.):0.;
        float crown=grain_relief(p.xz,chart,distance_m);
        float film=saturate(layer.z*75.);
        float edge=smoothstep(-0.002,0.006,layer.z-clamp(crown,-0.003,0.005)*(1.-film));
        float3 margin=o.hdr.rgb*lerp(float3(0.38,0.34,0.30),0.89,saturate(weather.z/25.));
        // A very thin, broken contact lobe catches light between grains.
        margin+=reflected*min(f,0.36)*0.59;
        color=lerp(margin,color,lerp(edge,1.,smoothstep(0.008,0.012,layer.z)));
    }
    if(debug==1){
        // Preserve the millimetre-film scale for pools. A 33 cm upper
        // bound hid the deeper reaches and the bed below a bridge.
        float range_m=river ? 1.5 : 1./3.;
        float level=saturate(sqrt(layer.z/range_m));
        color=lerp(float3(0.015,0.045,0.092),float3(0.12,0.86,0.93),level);
    }
    if(debug==2 || debug==3)color=float3(0.085,0.52,0.72);
    if(debug==4)color=lerp(float3(0.035,0.12,0.19),float3(0.82,0.33,0.056),mud);
    if(debug==5)color=reflected*f;
    if(debug==6)color=trans;
    if(debug==7)color=bent*0.5+0.5;
    if(debug!=0 && debug!=5)color*=scale;
    o.hdr=float4(clamp(color,0.,65504.),1.);
    return o;
}
