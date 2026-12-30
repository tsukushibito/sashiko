#ifndef WATERCOLOR_POINTS
#include "surface.hlsli"
#endif

Texture2D<float> shadowMap : register(t3);
SamplerState pointClamp : register(s4);

#ifdef DETAIL
#include "cascade.hlsli"
#include "contactTag.hlsli"
#include "indirect.hlsli"
#endif
#if !defined(DETAIL) || defined(INSPECTION)
#ifdef INSPECTION
#define castShadow coarseShadow
#endif
float castShadow(float3 world, float lightCosine) {
    if (view.sun.w <= 0) return 0;
    float4 p = float4(world, 1.0);
    float3 q = float3(dot(view.lightX, p), dot(view.lightY, p), dot(view.lightZ, p));
    float2 uv = 0.5 * q.xy + 0.5;
    float inside = saturate((1 - max(abs(q.x), abs(q.y))) * 20);
    if (inside == 0 || q.z < 0 || q.z > 1) return 0;
    float texel = view.textureInfo.w;
    float bias = texel * (1.2 + 2.8 * (1 - saturate(lightCosine)));
    float blocked = 0.0;
    // A tent filter keeps the cast shadow soft and deterministic.
    [unroll] for (int j = -2; j <= 2; ++j) {
        [unroll] for (int i = -2; i <= 2; ++i) {
            float z = shadowMap.SampleLevel(pointClamp, uv + float2(i,j) * texel, 0);
            blocked += (z + bias < q.z) ? float((3 - abs(i)) * (3 - abs(j))) : 0.0;
        }
    }
    return saturate(inside * view.sun.w * blocked / 81.0);
}

#endif

#ifdef INSPECTION
#undef castShadow
#endif
#if defined(DETAIL) || defined(WATERCOLOR_RECEIVER)
// Negative values in (-4,-2] carry a separate sheet profile.
float paperDarkness(uint bits) { return float((bits>>17)&63u)/63.0; }
float paperSpread(uint bits) { return float((bits>>12)&31u)/31.0; }

float washEdge(float2 position,float spread,out float wave,out float feather) {
    float2 paperPos=position*view.pixel.xy;
    float2 frame=paperPos-0.5;
    float2 brush=frame*float2(6.0,4.8);
    wave=grain(brush)+0.47*grain(turn(brush)*2.8+3.8);
    feather=grain(brush*7.2+wave)+0.33*grain(turn(brush)*19.0);
    float boundary=length(frame*float2(1.92,1.62))+0.22*wave+0.045*feather;
    return smoothstep(0.60+0.22*spread,1.045+0.11*spread,boundary);
}

// Alternate a diffuse wet front with a narrow, pigment-rich drying
// bank. The same mark crosses mesh boundaries and reflective surfaces.
float dryingFront(float2 position,float outer,float wave,float feather) {
    float2 p=position*view.pixel.xy*float2(24,16);
    float tide=grain(turn(p)*1.23+wave)+0.45*grain(p*3.6+feather);
    float tooth=grain(p*13.1)+0.56*grain(turn(p)*29.0);
    float front=outer+0.27*tide+0.105*tooth+0.13*feather;
    float dry=smoothstep(-0.14,0.20,grain(turn(p)*0.59)+0.55*wave);
    float pool=1-smoothstep(0.009,0.056,abs(front-0.78));
    float bend=smoothstep(0.07,0.70,front);
    float fringe=smoothstep(0.79,0.88,front);
    float lifted=lerp(smoothstep(0.07,1.01,front),0.72*bend+0.28*fringe,dry);
    return saturate(lerp(outer,lifted-0.22*pool*dry,0.86)+0.06*outer);
}

// Thin a layer by raising its transmittance to the remaining thickness.
// Lit strokes release the selected pigment as the dark top layer recedes.
float3 thinPigment(float3 color,uint bits,float opening,bool unlit) {
    float3 sheet=view.paper.rgb;
    float3 tint=float3((bits>>8)&15u,(bits>>4)&15u,bits&15u)/15.0;
    float3 trans=saturate(color/max(sheet,0.0001));
    float t=1-opening;
    float3 light=unlit ? trans : tint*tint;
    float3 pigment=lerp(trans,light,smoothstep(0.015,0.76,opening));
    float3 filtered=sheet*pow(max(0.00001,pigment),t*t);
    return lerp(color,filtered,smoothstep(0.0,0.08,opening));
}
#endif

struct Wash {
    float4 color : SV_Target0;
    float4 mask : SV_Target1;
};

#ifdef CAMERA_DITHER
// All layers share a screen-space Bayer threshold so that overlapping
// polygons cannot fill each other's holes.
float screenRank(uint2 p) {
    uint rank = 0;
    [unroll] for (uint bit = 0; bit < 4; ++bit) {
        uint2 b = (p >> bit) & 1u;
        rank = rank * 4u + (b.x ^ b.y) * 2u + b.y;
    }
    return (float(rank) + 0.5) / 256.0;
}
#endif

Wash main(Brush input) {
#ifdef CAMERA_DITHER
    if (screenRank(uint2(input.clip.xy)) >= input.coverage) discard;
#endif
    float4 mask = controls.SampleLevel(repeatUV, input.uv, 0);
    float wet = wetness(mask.b);
    float3 n = unitVector(input.normal);
    if (dot(n, toEye(input.position)) < 0) n = -n;
    float cosine = dot(view.sun.xyz, n);
    float shade = castShadow(input.position, cosine);
    float diffuse = smoothstep(-0.45, 0.93, cosine) * (1 - 0.84 * shade);
#ifdef BATCHED
    float4 ink = input.ink;
#ifdef DETAIL
    // A negative page density tags a contact receiver. Density itself
    // is constant across the draw, unlike the individual pigment.
    bool customAmbient = view.points[29].w != 0 && view.points[3].w != 0;
    float3 ambientRGB = customAmbient ? float3(view.points[21].w,view.points[23].w,view.points[25].w) : 0.18;
    bool surface = customAmbient;
    bool thinLayer = surface && view.points[41].w>1;
    bool reservePaper = surface && view.points[41].w < -1;
    bool distantStroke = ink.w == -7 || ink.w == -8;
    bool fadingReceiver = ink.w == -9;
    bool dense = ink.w == -5 || ink.w == -6;
    bool authored = ink.w == -2 || (dense && !thinLayer && !reservePaper)
                    || ink.w == -7 || (!reservePaper && (ink.w == -8 || fadingReceiver))
                    || (ink.w == -4 && !thinLayer && !reservePaper && view.points[43].w == 0);
    bool receiver = ink.w == -1 || ((thinLayer || reservePaper) && ink.w == -6) || (reservePaper && fadingReceiver);
    bool fixedInk = ink.w == -3;
    bool dryMark = ink.w == -4 && (reservePaper || thinLayer || view.points[43].w > 0);
    ink.w = paint.pigment.w;
#endif
#else
    float4 ink = paint.pigment;
#endif
    float3 pigment = saturate(ink.rgb);

#ifdef INSPECTION
    // Linear light before concentration, saturation, and paper. Settings
    // used by paper are available for inspection in the raw wash view.
    if (view.pixel.z == 1) {
        if (view.eye.w > 0.5) shade = coarseShadow(input.position, cosine);
        float3 direct = view.light.rgb * (surface ? saturate(cosine)*view.points[27].w : smoothstep(-0.45,0.93,cosine));
        float3 reserved;
        float3 lamps = illuminate(0,0,input.position,n,receiver,view.points[3].w!=0,reserved);
        float3 bounce = bounceLight(input.position,n)*paint.pigment.x;
        float ambient = 1 - saturate(occlusion(input.position)+paint.n2.z);
        float3 incident = (ambientRGB + direct*(1 - 0.84*shade) + lamps)*ambient + bounce;
        uint mode = uint(view.pixel.w*2.0);
        float3 result = 0.5*incident;
        if (mode == 2) result = pigment*incident;
        if (mode == 3) result = 0.5*direct;
        if (mode == 4) result = 1-shade;
        if (mode == 5) result = 0.5*lamps;
        if (mode == 6) result = 0.5*bounce;
        if (mode == 7) result = 1;
        float3 eligible=((ambientRGB+lamps-reserved)*ambient+bounce)/max(incident,0.00001);
        float tag = receiver && (mode <= 2 || mode == 7) ? packContact(0,mode==7 ? 1 : eligible) : 0.0;
        if (any(reserved>0) && mode<=2) tag=-tag;
        Wash sampleLight = {float4(result,tag),float4(0,0,0,0.5)};
        return sampleLight;
    }
#endif
    // Object-space concentration, stretched along the brush UVs. Do not
    // reseed on a camera move or when the skin palette changes.
    float2 uv = input.uv;
    float eddy = grain(uv * 6.0 + 3.7);
    float wash = 0.65 * eddy + 0.38 * grain(turn(uv) * 14.0 + eddy) +
                 0.17 * grain(uv * float2(55.0, 17.0) + eddy * 2.4);
    float variation = wash * view.paper.w * paint.n0.w;
    float strength = max(0.0, ink.w * (mask.a * (255.0 / 128.0)) * (1 + variation));

#ifdef DETAIL
    float3 color;
    float3 reserved;
    float3 unblocked;
    float key=authored ? 0 : view.points[3].w;
    // Reflectance is applied to linear irradiance. Only this product is
    // compressed. No pigment thresholds or additive shadow color.
    [branch] if (surface) {
        if (view.points[41].w == -1) {
            Wash albedoOnly = {float4(pigment,0),float4(0,0,0,0.5)};
            return albedoOnly;
        }
        float3 direct=saturate(cosine)*(1-0.84*shade)*view.light.rgb*view.points[27].w;
        float3 lamps=illuminate(0,0,input.position,n,receiver,true,reserved);
        float3 indirect=bounceLight(input.position,n)*paint.pigment.x;
        float visibility=1-saturate(occlusion(input.position)+paint.n2.z);
        float3 energy=(ambientRGB+direct+lamps)*visibility+indirect;
        float3 albedo=view.points[29].w==2 ? 0.5 : pigment;
        float3 radiance=authored ? pigment : albedo*energy;
        // Low illumination weakens chromatic response. Preserve
        // luminance and leave luminous surfaces and local pools alone.
        float adapt=view.points[33].w;
        if (adapt>0 && !authored) {
            float3 white=float3(view.points[35].w,view.points[37].w,view.points[39].w);
            float3 yWeight=float3(0.2126,0.7152,0.0722);
            float3 dusk=white*dot(radiance,yWeight)/max(dot(white,yWeight),0.0001);
            float local=dot(lamps+indirect,yWeight);
            float shadeWeight=1-smoothstep(0.055,0.46,local);
            radiance=lerp(radiance,dusk,adapt*shadeWeight);
        }
        color=mapLight(radiance,view.points[3].w);
        float before=max(radiance.r,max(radiance.g,radiance.b))*view.points[5].w;
        float after=max(color.r,max(color.g,color.b));
        float excess=max(0,before-after);
        float bleach=view.points[31].w*(excess/(excess+0.32));
        color=lerp(color,after.xxx,bleach);
        // Modulation about the mapped color preserves the base wash.
        // Flat views use the same lighting without stroke variation.
        if (view.pixel.z!=1) {
            // Long, bent strokes follow the mesh, not the screen. Center
            // modulation on the mapped wash, including the control texture.
            float flow=grain(uv*float2(9,2)+float2(eddy,0.32*eddy));
            float pool=grain(uv*float2(39,6)+float2(2*flow,eddy));
            float relief=(1.0-mask.a*(255.0/128.0))*0.34;
            float stroke=(flow*0.40+pool*0.34+relief)*paint.n0.w*view.paper.w;
            // Avoid a constant offset on small patches sharing a UV origin.
            float fine=grain(turn(uv)*24.0+eddy)-grain(uv*30.0-eddy);
            float grainAmount=clamp((variation*0.37+stroke+fine*0.34*view.paper.w*paint.n0.w)*ink.w,-0.6,0.6);
            float lightWash=smoothstep(0.5,0.96,dot(color,float3(0.2126,0.7152,0.0722)));
            float dilute=(thinLayer || reservePaper) ? 0 : lightWash*paint.controls.x*view.shade.w*view.points[41].w;
            color=lerp(color,1.0,saturate(dilute));
            if (view.points[43].w>32.0 && !dryMark && !authored) {
                // Pool the wash around midtone transitions in object space.
                float side=cosine+0.35*flow+0.27*pool;
                float rim=1-smoothstep(0.02,0.25,abs(side-0.23));
                float bank=1-smoothstep(0.02,0.25,abs(side+0.02));
                grainAmount += (0.34*(rim-bank)+0.22*flow)*paint.n0.w;
            }
            color=saturate(color+grainAmount*min(color,1-color));
            [branch] if (reservePaper && !dryMark && (!authored || distantStroke)) {
                uint code=uint(-view.points[41].w);
                bool interior=code==4u || code==5u;
                bool backdrop=code<=5u;
                uint control=asuint(-view.points[41].w);
                float k=backdrop ? 1.0 : float(code>>18)/42.0;
                float3 sheet=backdrop ? view.paper.rgb : float3((code>>12)&63u,(code>>6)&63u,code&63u)/63.0;
                float dim=backdrop ? paperDarkness(control) : 1-smoothstep(0.15,0.80,sheet.g);
                if (interior) dim=-view.points[41].w-4.0;
                float deposit=saturate(mask.a*(255.0/128.0));
                float3 spill=lamps*visibility+indirect;
                float local=smoothstep(0.11,1.23,dot(spill,float3(0.2126,0.7152,0.0722)));
                float sunlit=smoothstep(0.09,0.88,cosine-0.68*shade+0.30*flow);
                float rim=0.0;
                if (distantStroke || fadingReceiver) {
                    float wave,feather;
                    float outer=washEdge(input.clip.xy,backdrop ? paperSpread(control) : 0.0,wave,feather);
                    if (interior) outer=0;
                    float z=eyeDepth(input.clip.z)/max(view.range.y,0.001);
                    float farWash=smoothstep(0.022,0.115,z);
                    float d=deposit*(0.67+0.49*wave+0.23*feather+0.27*flow);
                    float coverage=smoothstep(0.08,0.73,d)*(1-outer);
                    float gap=distantStroke ? (1-coverage*0.81)
                               : saturate(0.96*outer+farWash*(1-coverage)*0.66);
                    gap*=1-local*0.94;
                    float opacity=saturate(k*gap);
                    float3 reservedColor=lerp(color,sheet,opacity);
                    if (interior) {
                        opacity*=1-dim;
                        reservedColor=lerp(color,sheet,opacity);
                    } else if (backdrop && dim>0) {
                        float opening=dryingFront(input.clip.xy,outer,wave,feather);
                        float3 glaze=thinPigment(color,control,opening,authored);
                        reservedColor=lerp(reservedColor,glaze,dim);
                        opacity=lerp(opacity,opening,dim);
                    }
                    color=reservedColor;
                    rim=opacity;
                }
                if (!distantStroke) {
                    float bright=smoothstep(0.12,0.78,dot(color,float3(0.2126,0.7152,0.0722)));
                    float3 exposed=lerp(sheet,saturate(sheet+spill*0.65),dim*local);
                    if (backdrop) exposed=lerp(sheet,sheet*saturate(spill*0.65),dim);
                    float face=lerp(sunlit,local,dim);
                    float breakUp=0.36*flow+0.25*pool+0.37*(1-deposit);
                    float reserve=smoothstep(0.42,1.04,face+breakUp);
                    float lift=k*paint.controls.x*view.shade.w*reserve*(0.28+bright*0.72);
                    float strength=saturate(lift*(dense ? 0.51 : 1.0))*(1-rim);
                    float shadow=(1-sunlit)*(1-local)*(1-dim)*(1-rim);
                    float3 tint=lerp(1.0,view.shade.rgb,saturate(k*0.66*shadow));
                    color=lerp(color*tint,max(color,exposed),strength);
                }
            }
            [branch] if (thinLayer && !dryMark) {
                uint code=uint(view.points[41].w);
                float retained=dense ? 0.14 : 1.0;
                float amount=float(code>>19)/31.0*retained;
                float veil=float((code>>15)&15u)/15.0*retained;
                float3 sheet=float3((code>>10)&31u,(code>>5)&31u,code&31u)/31.0;
                // Local irradiance can illuminate a dim substrate. Limit
                // it to the hue of the source and the reflected value.
                float3 light=lamps*visibility+indirect;
                float value=dot(color,float3(0.2126,0.7152,0.0722));
                float lit=smoothstep(0.045,0.50,value);
                float3 support=saturate(sheet+light*(0.31*lit));
                float3 backing=max(color,support);
                // Bent bands and reservoirs stay on the material. Tooth
                // belongs to the sheet, with no previous-frame samples.
                float bend=grain(turn(uv)*3.7+0.7*eddy);
                float strokeField=grain(uv*float2(7,3)+float2(bend,0.7*flow));
                float streak=0.82*strokeField+0.51*flow+0.30*pool;
                float2 px=input.clip.xy/max(0.01,view.pixel.w);
                float tooth=grain(turn(px)*float2(0.38,0.79))+0.48*grain(px*0.21);
                float skip=smoothstep(0.17,0.40,tooth+0.17*streak);
                float broken=smoothstep(0.38,0.81,value)*smoothstep(0.12,0.46,streak);
                // Lay down three overlapping washes. A scalloped wet
                // front displaces pigment to a narrow drying bank.
                float first=streak+0.17*eddy;
                float second=grain(turn(uv)*float2(5.1,9.2)+float2(pool,eddy))+0.28*bend;
                float overlap=smoothstep(-0.12,-0.02,first)+smoothstep(0.03,0.14,second);
                float frost=grain(uv*float2(17,13)+float2(second,first));
                float front=first+0.38*second+0.23*frost+0.086*tooth-0.19;
                float bank=1-smoothstep(0.015,0.067,abs(front));
                float water=smoothstep(0.03,0.09,front);
                float reserve=broken*smoothstep(0.16,0.32,second+0.65*tooth);
                float thin=0.04+0.23*lit+0.17*overlap+0.38*streak
                          +0.30*skip+0.16*broken+0.21*water-0.49*bank;
                float thickness=clamp(1-amount*thin,0.055,1.46);
                thickness*=1-saturate(1.7*amount*reserve);
                float3 trans=saturate(color/max(backing,0.0001));
                float3 glazes=backing*pow(max(0.00001,trans),thickness);
                // Redistribute pigment even where little light penetrates.
                float poolGain=1+amount*(0.23*streak+0.20*skip-0.031
                                +0.094*water-0.14*bank)*(1-lit);
                // Deeper washes show more of the substrate. Smooth the
                // transition in projected depth, including parallel views.
                float depthRatio=eyeDepth(input.clip.z)/max(0.001,view.range.y);
                float distant=smoothstep(0.012,0.41,depthRatio);
                // Suppress small value changes between broad washes
                // without introducing a hard contour on a moving mesh.
                float y=dot(glazes,float3(0.2126,0.7152,0.0722));
                float stepY=y+0.048*first;
                float level=0.12+0.27*smoothstep(0.17,0.31,stepY)
                                  +0.31*smoothstep(0.45,0.61,stepY)
                                  +0.24*smoothstep(0.75,0.87,stepY);
                float bias=clamp(level-y,-0.09,0.09);
                glazes*=1+amount*lit*bias/max(y,0.10)*(0.75+0.25*distant);
                float mist=veil*(0.18+0.31*distant)*(1+0.45*streak+0.26*tooth);
                float dim=1-smoothstep(0.14,0.62,sheet.g);
                mist*=1-0.75*dim*lit;
                mist+=0.23*amount*distant*(1-dim);
                glazes=lerp(glazes,sheet,saturate(mist));
                glazes*=1-0.09*amount*bank;
                float peak=max(color.r,max(color.g,color.b));
                float floorRatio=min(color.r,min(color.g,color.b))/max(0.0001,peak);
                float floorValue=floorRatio*max(glazes.r,max(glazes.g,glazes.b));
                color=saturate(max(glazes,floorValue)*poolGain);
            }
        }
        unblocked=color*((direct+reserved)*visibility/max(0.0001,energy));
    } else if (key!=0) {
        float3 lamps=illuminate(0,0,input.position,n,receiver,view.points[3].w!=0,reserved);
        float3 bounce=bounceLight(input.position,n)*paint.pigment.x;
        float ambient=1-saturate(occlusion(input.position)+paint.n2.z);
        float3 direct=diffuse*view.light.rgb;
        float3 energy=(ambientRGB+direct+lamps)*ambient+bounce;
        float3 lightRGB=mapLight(energy,key);
        float peak=max(lightRGB.x,max(lightRGB.y,lightRGB.z));
        float3 hue=lightRGB/max(0.0001,peak);
        // Use the mapped light to open the cool underpainting. Only the
        // authored pigment settings may dilute a stroke towards paper.
        float openWash=saturate((peak-0.075)/0.61);
        float area=max(1e-5,paint.controls.w);
        float tilt=saturate((cosine-1+area+0.24*area*variation)/area);
        float da=tilt*(1-shade)*openWash;
        float3 lit=saturate(pigment+da*paint.controls.y*view.light.w*hue);
        float3 diluted=lerp(lit,1.0,saturate(paint.controls.x*view.shade.w*da));
        float3 cool=lerp(diluted*view.shade.rgb,view.shade.rgb,0.22);
        color=lerp(cool,diluted,0.20+0.80*openWash);
        // Let a warm wash reveal luminous pigment without desaturating
        // the painted surface or applying a second highlight curve.
        float warmth=saturate((lightRGB.r-lightRGB.b-0.18)*1.65);
        color*=lerp(1.0,hue,0.18*openWash);
        color=lerp(color,max(color,hue*0.86),0.44*warmth);
        // Recover the local share of the mapped hue. This is a pigment
        // blend; the uncompressed light never enters the paper pass.
        float stain=view.points[7].w;
        if (stain>=2) stain-=2;
        float3 localHue=lightRGB*(lamps*ambient+bounce)/max(0.0001,energy);
        color=lerp(color,max(color,hue),saturate(localHue*stain));
        // Preserve the value range of dense pigments. Tagged fine marks
        // retain the authored pigment, including a faintly lit paper white.
        float density=1-smoothstep(0.022,0.155,dot(pigment,float3(0.2126,0.7152,0.0722)));
        float keep=view.points[13].w*density;
        if (fixedInk) {
            color=lerp(color,pigment*lerp(1.0,hue,0.075*warmth),view.points[19].w);
        } else {
            color=lerp(color,min(color,0.008+pigment*1.25),keep);
        }
        // Warm reflected light on cool washes can form a magenta fringe.
        // Borrow the source chroma locally, keeping the stroke modulation.
        float chroma=view.points[15].w;
        if (receiver && chroma>0) {
            float3 localLight=lamps*ambient+bounce;
            float amount=smoothstep(0.018,0.43,localLight.r-localLight.b);
            float3 tint=localLight/max(0.0001,localLight.r);
            // Leave saturated warm pigments intact. Neutralise the cool
            // base first, then transfer the light hue towards the emitter.
            float warmInk=smoothstep(0.035,0.24,pigment.r-pigment.g);
            float red=color.r*(1+0.16*amount);
            float3 target=float3(red,max(color.g,red*tint.g),min(color.b,red*(0.095+tint.b)));
            color=lerp(color,target,amount*chroma*(1-keep)*(1-warmInk));
        }
        unblocked=color*(direct+reserved)*ambient/max(0.0001,energy);
        if (paint.pigment.z>0.5) {
            Wash only={float4(bounce,0),float4(0,0,0,0.5)};
            return only;
        }
    } else {
#endif
    // Add the luminous hue in the user-selected portion of the lit
    // hemisphere (cangiante), then dilute that pigment toward the paper.
    float area = max(1e-5, paint.controls.w);
    float da = saturate((cosine - 1 + area + 0.24 * area * variation) / area) * (1 - shade);
    float3 lit = saturate(pigment + da * paint.controls.y * view.light.w * view.light.rgb);
    float3 diluted = lerp(lit, 1.0, saturate(paint.controls.x * view.shade.w * da));

    // An underpainting of cool pigment unifies self-shadow and cast shadows.
    // Its strength is separate from the directional pigment and the paper.
    float light = saturate(diffuse + 0.10 * variation);
    float3 cool = lerp(diluted * view.shade.rgb, view.shade.rgb, 0.22);
#ifndef DETAIL
    float3 color;
#endif
    color = lerp(cool, diluted, 0.20 + 0.80 * light);
#ifdef WATERCOLOR_POINTS
#ifdef DETAIL
    // Preserve the shape of the cast shadow on dilute light pigments.
    // Local lamps and bounced light are independent of the sun.
    color *= 1 - 0.32*shade;
    // Isolate the direct increment above the no-sun underpainting.
    float3 directOnly=max(0,color-lerp(cool,diluted,0.20)*(1-0.32*shade));
#endif
#ifdef DETAIL
    color = illuminate(color, pigment, input.position, n, receiver,false,reserved);
#else
    float3 reserved;
    color = illuminate(color, pigment, input.position, n, false,false,reserved);
#endif
#endif
#ifdef DETAIL
    float3 irradiance = bounceLight(input.position,n);
    // The three draw pigment slots are free on this path (flat instance RGB).
    float gain = paint.pigment.x;
    float3 incoming = min(16.0, irradiance * gain);
    float3 response = lerp(pigment, 0.24 + 0.76*pigment, paint.pigment.y);
    float3 room = (1 - color) * response;
    // Leave chromatic headroom even on a bright, strongly diluted stroke.
    float3 reflected = lerp(room, max(room,0.13*response),paint.pigment.y) * incoming / (1 + paint.pigment.y*incoming);
    if (paint.pigment.z > 0.5) {
        Wash only = {float4(paint.pigment.z > 1.5 ? irradiance : reflected,0), float4(0,0,0,0.5)};
        return only;
    }
    float ambientFactor = 1 - saturate(occlusion(input.position) + paint.n2.z);
    color = color * ambientFactor + reflected;
    unblocked=(directOnly+reserved)*ambientFactor;
    }
#endif
    float3 reflection = view.paper.rgb * pow(max(0.0001, color), strength);
#ifdef DETAIL
    if (surface) reflection = color;
#endif
    float distortion = paint.n1.w * mask.r;
    float granulation = paint.n2.w * mask.g;
#ifdef DETAIL
    if (reservePaper) granulation*=distantStroke ? 0.39 : 0.61;
#endif
    // Store the two components in spare alpha channels. The y displacement
    // is bounded by 1.95 px before applying the local and camera gains.
    // Shadow inspection consumes no displacement and reuses the x channel.
    float2 tremor = input.tremor * (mask.r * (255.0 / 128.0));
    float x = view.pixel.z == 7 ? shade : tremor.x;
#ifdef DETAIL
    // Tremor stays within +/-6 pixels. The contact pass removes the tag.
    if (receiver && view.pixel.z == 0) {
        float3 fraction=1-unblocked/max(0.0001,color);
        x=packContact(x,fraction);
        if (any(reserved>0)) x=-x;
    }
#endif
    float y = (128.0 + 32.0 * tremor.y) / 255.0;
#ifdef DETAIL
    // Zero all four channels only for a protected stroke. The ordinary
    // y displacement may reach zero, so testing y alone is insufficient.
    if (dryMark) {
        Wash crisp = {float4(reflection,0),float4(0,0,0,0)};
        return crisp;
    }
#endif
    Wash result = {float4(reflection, x), float4(distortion, granulation, wet, y)};
    return result;
}
