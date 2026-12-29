// One paper boundary for an entire linear image, including overlays.
#include "noise.hlsli"
#include "view.hlsli"
Texture2D<float4> painting : register(t1);
SamplerState nearest : register(s2);

float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 uv=position.xy*view.pixel.xy;
    float3 color=painting.SampleLevel(nearest,uv,0).rgb;
    float2 v=abs(uv*2-1);
    float2 aspect=view.range.xy;
    float2 side=0.5*(1-v)*aspect;
    float distance=min(side.x,side.y);
    float corner=pow(v.x*v.y,2.1);
    float reach=view.range.z;
    float limit=view.pixel.w>0 ? 4.35 : 1.75+1.9*corner+1.2*view.range.w;
    float relief=view.effects.x;
    float deposit=view.effects.y;
    float2 uvPaper=(uv-0.5)*aspect;
    // Slant illumination across ridges of a cold-pressed surface.
    // Derive both the highlight and its short shadow from the same height.
    float fibre=0;
    if (relief>0 || deposit>0) {
        float2 warp=float2(grain(uvPaper*43.0),grain(turn(uvPaper)*72.3));
        float2 field=turn(uvPaper)*156.0+warp*0.80;
        float coarse=grain(field)-grain(field+float2(0.52,0.45));
        float2 pores=turn(field)*1.85+warp;
        float fine=grain(pores)-grain(pores+float2(0.29,0.60));
        fibre=clamp((coarse+0.86*fine+0.50*grain(field*0.53))*3.05,-2.6,2.6);
        // Leave specular and self-luminous peaks alone.
        float guard=1-smoothstep(0.68,0.88,max(color.r,max(color.g,color.b)));
        // A reflected point may be dimmer than a broad pale wash.
        // Use its contrast with the surrounding ink as well as its peak.
        float2 offset=3.6*view.pixel.xy;
        float low=min(luminance(painting.SampleLevel(nearest,uv+offset,0).rgb),
                      luminance(painting.SampleLevel(nearest,uv-offset,0).rgb));
        low=min(low,min(luminance(painting.SampleLevel(nearest,uv+float2(offset.x,-offset.y),0).rgb),
                        luminance(painting.SampleLevel(nearest,uv+float2(-offset.x,offset.y),0).rgb)));
        guard*=1-smoothstep(0.13,0.31,luminance(color)-low);
        color=saturate(color*(1+guard*fibre*relief*0.070));
    }
    if (distance>reach*limit) return float4(color,1);
    float2 p=(uv-0.5)*aspect;
    float wave=grain(p*5.1)+0.47*grain(turn(p)*14.7+3.8);
    float feather=grain(p*32.2+wave)+0.33*grain(turn(p)*97.0);
    float tide=grain(turn(p)*17.23+wave)+0.45*grain(p*53.6+feather);
    float tooth=grain(p*197.1)+0.56*grain(turn(p)*413.0);
    float dry=smoothstep(-0.14,0.20,grain(turn(p)*9.59)+0.55*wave);
    float inner=distance/reach-1.76*corner;
    float front=inner+0.69*wave+0.23*tide+0.15*feather+0.068*tooth;
    float swell=grain(turn(p)*3.45+float2(5.7,2.1));
    float drift=1.14*swell+0.82*wave+0.34*grain(p*8.7+tide);
    front+=view.range.w*clamp(drift,-0.93,0.58);
    // Successive retreats of the wet front leave narrow deposits.
    float edge=front+0.038*tooth;
    float bank0=1-smoothstep(0.009,0.039,abs(edge-0.39));
    float bank1=1-smoothstep(0.010,0.050,abs(edge-0.62-0.06*tide));
    float bank2=1-smoothstep(0.008,0.047,abs(edge-0.88+0.10*feather));
    float blend=smoothstep(0.31,1.13,front);
    float steps=0.23*smoothstep(0.34,0.42,edge)
               +0.32*smoothstep(0.56,0.67,edge-0.06*tide)
               +0.45*smoothstep(0.78,0.98,edge+0.10*feather);
    float bank=(0.16*bank0+0.21*bank1+0.19*bank2)*(0.31+0.69*dry);
    float t=saturate(lerp(blend,steps,0.47+0.53*dry)+bank);
    if (view.pixel.z>0) {
        // A wet stretch can lift several bands at once. Elsewhere let
        // nearly undiluted pigment meet the sheet along a short lip.
        float flow=grain(p*8.25+wave)+0.46*grain(turn(p)*24.7+feather);
        float wet=smoothstep(-0.18,0.25,flow+0.28*tide);
        float broken=smoothstep(0.05,0.31,dry*0.33+feather-0.18);
        float lengthScale=lerp(0.085,0.91,wet);
        float sweep=smoothstep(0.64-lengthScale*0.5,0.64+lengthScale*0.5,front);
        float mark=lerp(sweep,t,broken*0.59);
        t=lerp(t,mark,view.pixel.z);
    }
    t*=smoothstep(0.12,0.37,distance/reach);
    // Large, round washes on the sheet. Use isotropic fields at each
    // scale, independent of the direction of the nearest side.
    float reachFraction=view.pixel.w;
    if (reachFraction>0) {
        float2 q=turn(p);
        float2 curl=float2(grain(p*5.3+3.4),grain(q*4.6-1.5));
        float body=grain(q*3.35+curl*0.36)+0.65*grain(turn(q)*5.7+4.2);
        float bloom=grain(p*10.6+0.53*curl)+0.43*grain(q*21.5+wave*0.27);
        float cloud=body+0.46*bloom+0.088*tide+0.022*tooth;
        float radius=min(0.38,3.76*reach);
        float roundCorner=radius-length(max(0,radius-side))+max(0,distance-radius);
        float localWidth=reach*clamp(1.27+1.25*body+0.48*bloom,0.64,2.12);
        float paper=max(0.032,1-reachFraction);
        float center=roundCorner/localWidth;
        float shape=center+0.51*cloud;
        float outer=min(0.82,paper+0.34*body-0.10*bloom);
        float core=smoothstep(outer,1.13,shape);
        float glaze=smoothstep(outer-0.23,0.88,center+0.23*wave+0.37*bloom);
        float pool=smoothstep(0.08,0.46,cloud+0.28*feather);
        float wash=lerp(core,glaze,0.27+0.29*pool);
        float edge=smoothstep(0.016,0.14+0.14*(1-pool),distance/reach);
        float stain=smoothstep(-0.09,0.57,shape+0.25*bloom-paper);
        t=saturate(wash+0.16*pool*stain*(1-wash))*edge;
    }
    if (deposit>0 && t>0 && t<1) {
        // Broad pools, with isolated reserves only in the dilute fringe.
        float puddle=grain(turn(p)*9.6+0.24*wave)+0.68*grain(p*18.5+0.2*feather);
        float valley=0.186*puddle-0.002*fibre;
        float gap=smoothstep(0.415,0.5,grain(turn(p)*112.7+wave));
        t=saturate(t+deposit*(valley-0.046*gap*(1-smoothstep(0.03,0.22,t)))*4*t*(1-t));
    }
    if (t>=1) return float4(color,1);
    float3 sheet=saturate(view.paper.rgb*(0.997+0.026*tooth+0.010*feather));
    // Remove neutral density faster than the chromatic component.
    // Never substitute another pigment for a dark or neutral stroke.
    float3 trans=clamp((color+0.003)/max(sheet+0.003,0.003),0.00001,1);
    float peak=max(trans.r,max(trans.g,trans.b));
    float3 hue=trans/peak;
    float saturation=lerp(1.45,0.62,view.pixel.z);
    if (reachFraction>0) {
        saturation=0.91;
        sheet*=1+0.073*tooth*(1-t)*smoothstep(0.0,0.16,t);
    }
    if (relief>0) {
        sheet=saturate(view.paper.rgb*(1+fibre*relief*0.070));
        trans=clamp((color+0.003)/max(view.paper.rgb+0.003,0.003),0.00001,1);
        peak=max(trans.r,max(trans.g,trans.b));
        hue=trans/peak;
    }
    float3 filtered=sheet*pow(peak,t*t)*pow(hue,t*(1.0+saturation*(1-t)));
    return float4(lerp(color,filtered,smoothstep(0.0,0.12,1-t)),1);
}
