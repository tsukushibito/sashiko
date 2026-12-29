#include "view.hlsli"
#include "noise.hlsli"

Texture2D<float4> wash : register(t1);
Texture2D<float4> control : register(t2);
Texture2D<float> depth : register(t3);
Texture2D<float4> gaussian : register(t4);
Texture2D<float4> bleed : register(t5);
SamplerState smoothClamp : register(s6);
SamplerState pointClamp : register(s7);
Texture2D<float4> reduced : register(t8);

// The relief is fixed to the drawing surface, in display pixels. The small
// elongated grains sit on a lower-frequency uneven bed of pressed fibres.
float3 surface(float2 p) {
    float2 q = p / view.pixel.w;
    float cloud = grain(turn(q) * 0.031);
    float2 tilt = float2(grain(q * 0.29), grain(turn(q) * 0.32 + 8.2));
    float2 warp = float2(grain(q * 0.071), grain(q * 0.104 + 5.8));
    float lint = grain(turn(q) * float2(0.45, 1.2) + tilt);
    float height = 0.45 * cloud + 0.53 * (tilt.x + tilt.y) + 0.68 * lint;
    return float3(tilt * 0.9 + warp * 1.65, height);
}

// Recheck each contributing half-size texel at the original, full-size
// destination depth. A bilinear color lookup alone can cross a dry contour.
float3 diffuse(float2 uv, float3 color, float wet, float z) {
    float2 loc = uv / view.pixel.xy * 0.5 - 0.5;
    float2 weight = frac(loc);
    float2 origin = floor(loc);
    float3 delta = 0;
    float amount = saturate(wet * view.effects.x);
    [unroll] for (int y = 0; y <= 1; ++y) {
        [unroll] for (int x = 0; x <= 1; ++x) {
            float2 block = clampBlock(origin + float2(x,y));
            float2 p = (block + 0.5) * view.textureInfo.yz;
            float4 b = bleed.SampleLevel(pointClamp, p, 0);
            float3 dry = gaussian.SampleLevel(pointClamp, p, 0).rgb;
            float front = eyeDepth(depth.SampleLevel(pointClamp, laneUV(block, blockLane(b.a)), 0));
            float w = (x == 0 ? 1-weight.x : weight.x) * (y == 0 ? 1-weight.y : weight.y);
            // Dry receivers retain full-resolution details. Only transfer
            // the pigment deposited on them by strictly nearer wet strokes.
            float3 base = reduced.SampleLevel(pointClamp, p, 0).rgb;
            float3 change = lerp(dry - base, b.rgb - color, amount);
            float donor = blockWet(b.a);
            float3 ink = lerp(dry, b.rgb, donor);
            float crossing = front < z - view.range.w ? donor : amount;
            delta += w * (abs(front - z) <= view.range.w ? change : crossing * (ink - color));
        }
    }
    return saturate(color + delta);
}

#ifdef CONTACT_PAPER
// Measure both axes in short-side units. Grain and the long dry
// streaks stay on the page when the observer or an object moves.
float3 margin(float3 color, float2 pos, float3 tooth) {
    uint code = uint(abs(view.points[45].w));
    if (code==0) return color;
    float2 size = round(1.0 / view.pixel.xy);
    float unit = 1.0 / min(size.x,size.y);
    float2 sides = min(pos,size-pos)*unit;
    float dist = min(sides.x,sides.y);
    if (dist>=0.135) return color;
    float strength = float(code>>18)/63.0;
    float3 sheet = float3((code>>12)&63u,(code>>6)&63u,code&63u)/63.0;
    float2 uv = pos*unit;
    float corner = 1-smoothstep(0.03,0.17,max(sides.x,sides.y));
    float longWave=grain(uv*9.0)+0.55*grain(uv*25.0+11.5);
    float fibres=lerp(grain(uv*float2(232,16)),grain(uv*float2(16,232)),
                      smoothstep(-0.012,0.012,sides.x-sides.y));
    if (view.points[45].w<0) {
        float2 t=pos/size;
        float reach=sides.x<sides.y ? (t.x<0.5 ? 1.16 : 0.71) : (t.y<0.5 ? 0.88 : 1.32);
        float endA=length((t-float2(0.32,0.0))*float2(9.1,18.0));
        float endB=length((t-float2(1.0,0.69))*float2(22.0,6.4));
        float gap=max(corner,1-smoothstep(0.0,1.0,min(endA,endB)));
        float surface=0.56*tooth.z+0.39*fibres;
        float stroke=gap*(0.084+0.051*longWave+0.041*surface)*reach*strength;
        float left=stroke-dist;
        float open=gap*smoothstep(-0.008,0.011,left)*saturate(1.88*strength);
        float sparse=smoothstep(0.04,0.51,surface+0.23*longWave);
        float falloff=1-smoothstep(0,0.095*reach,dist);
        float show=saturate(open+strength*falloff*(0.036+0.45*sparse));
        return lerp(color,sheet*(1+0.16*surface),show*(1-smoothstep(0.09,0.135,dist)));
    }
    float top = -0.026+0.059*strength*strength+strength*(0.049*longWave+0.038*corner);
    float paint = top-dist + (0.017*tooth.z+0.018*fibres)*strength;
    float open = smoothstep(-0.039,0.006,paint);
    float fleck = smoothstep(-0.38,0.3,tooth.z+fibres);
    float water = lerp(0.17,1.0,smoothstep(0.25,0.62,strength));
    float coverage = saturate(water*open+0.16*fleck*smoothstep(-0.05,0.01,paint));
    float tide = (1-smoothstep(0.0,0.004,abs(paint+0.023))) * fleck;
    float3 grainPaper = sheet*(0.976+0.095*tooth.z+0.034*fibres);
    float3 edge = lerp(color*(1.0-0.13*water*tide),grainPaper,coverage);
    return lerp(color,edge,(1-smoothstep(0.095,0.135,dist))*saturate(strength*4));
}

// Pick up paint on both sides of the boundary along a local brush
// direction. Width, flow and gaps are continuous on the paper. There is
// no history, and no contrast clipping for ordinary-pigment transfers.
float3 wick(float2 uv, float3 center, float z, float size, float3 paper) {
    float2 q = uv / view.pixel.xy * (720.0 * max(view.pixel.x,view.pixel.y));
    float bend = grain(q*0.037);
    float2 axis = normalize(float2(0.83+grain(q*0.025+1.5),2.9*bend));
    float2 crossAxis = float2(-axis.y,axis.x);
    float pressure = grain(turn(q)*float2(0.037,0.07)+bend) + 0.30*paper.z;
    float wet = smoothstep(-0.31,0.24,pressure+0.10);
    float width = size * (0.34+0.68*wet) / (720.0*max(view.pixel.x,view.pixel.y));
    float drift=clamp(1.65*bend + 0.32*paper.x,-0.79,0.79);
    float3 sum = 0;
    float boundary = 0;
    [unroll] for (int i=0; i<8; ++i) {
        float2 dir = (i%4)<2 ? axis : crossAxis*0.78;
        float r=(i<4 ? 0.38 : 0.94) * ((i%2)==0 ? 1 : -1);
        float2 sampleUV = uv + width*view.pixel.xy*(dir*r + drift*axis);
        float4 mask=control.SampleLevel(pointClamp,sampleUV,0);
        float d=eyeDepth(depth.SampleLevel(pointClamp,sampleUV,0));
        float3 c=wash.SampleLevel(smoothClamp,sampleUV,0).rgb;
        float3 diff = any(mask!=0) ? c-center : 0;
        float contrast = smoothstep(0.02,0.11,length(diff));
        float edge = max(contrast,smoothstep(0.03,0.18,abs(z-d)));
        boundary=max(boundary,edge);
        // Condense only extreme highlights to avoid a luminous ring.
        float lum = max(luminance(c),luminance(center));
        float bloom = 1.0-0.63*smoothstep(0.52,0.97,lum);
        sum += diff * bloom * (i<4 ? 0.16 : 0.09);
    }
    return center + sum*(0.97*wet*boundary);
}

// Exchange a bounded fraction across discontinuities. Use paired samples
// in a paper-fixed field so changing the camera cannot drag old pigment.
float3 wetEdge(float2 uv, float3 base, float z, float wet, float gain, float3 tooth) {
    float2 p = uv / view.pixel.xy;
    float flow = grain(turn(p) / 21.0);
    float reach = saturate(0.58 + flow + 0.37 * tooth.z);
    float width = (1.1 + 4.6 * gain * reach) * view.pixel.w;
    float2 axis = float2(1.0, flow + 0.22 * tooth.x);
    float2 across = float2(-axis.y, axis.x);
    float3 delta = 0;
    [unroll] for (int i=0; i<4; ++i) {
        float2 stepUV = (i<2 ? axis : across) * ((i%2)==0 ? width : -width) * view.pixel.xy;
        float2 q = uv + stepUV;
        float4 other = control.SampleLevel(pointClamp,q,0);
        float3 c = wash.SampleLevel(smoothClamp,q,0).rgb;
        float d = eyeDepth(depth.SampleLevel(pointClamp,q,0));
        float boundary = max(smoothstep(0.012,0.08,abs(d-z)),
                             smoothstep(0.02,0.12,length(c-base)));
        float uptake = saturate(0.25 + max(wet,other.b));
        float3 limit = 0.053 + 0.49 * min(base,c);
        if (any(other != 0)) delta += boundary * uptake * clamp(c-base,-limit,limit);
    }
    return base + delta * (0.24 * gain * reach);
}
#endif

float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 uv = position.xy * view.pixel.xy;
    float3 paper = surface(position.xy);
    float4 mask = control.SampleLevel(pointClamp, uv, 0);
    float4 raw = wash.SampleLevel(smoothClamp, uv, 0);
    float z = eyeDepth(depth.SampleLevel(pointClamp, uv, 0));
    float mode = view.pixel.z;
    if (mode == 1) return float4(raw.rgb, 1);
    if (mode == 2) return float4(mask.rgb, 1);
    if (mode == 3) return float4((z / max(view.range.y, 1e-20)).xxx, 1);
    if (mode == 6) return float4(saturate(0.5 + 0.45 * paper), 1);
    if (mode == 7) return float4((1 - raw.a).xxx, 1);

#ifdef CONTACT_PAPER
    float spread = view.points[43].w;
    if ((spread>0 || abs(view.points[41].w)>1) && all(mask==0)) {
        if (view.points[45].w!=0) return float4(saturate(margin(raw.rgb,position.xy,paper)),1);
        return float4(raw.rgb,1);
    }
    raw.a = wash.SampleLevel(pointClamp, uv, 0).a;
    if (abs(raw.a) >= 8.0) raw.a = (float(contactCode(abs(raw.a))%32)-16)*0.25;
#endif
    float2 tremor = float2(raw.a, (mask.a * 255.0 - 128.0) / 32.0);
    float2 offset = paper.xy * mask.r * view.effects.z * 3.4 - view.eye.w * tremor;
    float2 pos = uv + offset * view.pixel.xy;
    float4 local = control.SampleLevel(pointClamp, pos, 0);
    float d = eyeDepth(depth.SampleLevel(pointClamp, pos, 0));
    // If both ends of the displacement miss a foreground stroke, keep the
    // bilinear footprint on its pixel. A single silhouette can still move
    // by the full offset. Keep the stroke's wetness and depth at the tie.
    float2 opposite = uv - offset * view.pixel.xy;
    float other = eyeDepth(depth.SampleLevel(pointClamp, opposite, 0));
    if (min(d, other) > z + view.range.w) {
        pos = uv + clamp(offset, -0.5, 0.5) * view.pixel.xy;
        local = mask;
        d = z;
    }
    float4 paint = wash.SampleLevel(smoothClamp, pos, 0);
    float3 color = diffuse(pos, paint.rgb, local.b, d);
#ifdef CONTACT_PAPER
    if (spread>0) {
        // Limit long-range diffusion into dark dry paper. Most of the
        // exchange can then take place at the shorter wet boundary.
        // Bound both signs: limiting only brighter donors causes a
        // systematic luminance loss along silhouettes.
        float3 limit = 0.013 + 0.028 * min(paint.rgb,color);
        float3 bounded = paint.rgb + clamp(color-paint.rgb,-limit,limit);
        color = lerp(color,bounded,saturate(spread*1.8));
        if (all(local==0)) color=raw.rgb;
        if (spread>1.0) {
            float reach=spread-(spread>32.0 ? 33.0 : 1.0);
            color=wick(uv,color,z,reach,paper);
        } else {
            color=wetEdge(uv,color,z,mask.b,spread,paper);
        }
    }
#endif
    if (mode == 4) return float4(color, 1);

    // Pigment accumulates on the darker side of a transition. Suppress
    // gradual gradients and weaken the tide line in wet-in-wet areas.
    float2 halfUV = pos * (0.5 / view.pixel.xy) * view.textureInfo.yz;
    float blur = gaussian.SampleLevel(smoothClamp, halfUV, 0).a;
    float edge = smoothstep(0.015, 0.27, blur - luminance(paint.rgb));
    edge *= 1.0 - local.b;
    if (mode == 5) return float4(edge.xxx, 1);

    float concentration = 1.0 + edge * view.effects.y * 0.77;
    concentration -= paper.z * view.effects.w * local.g * 0.73;
    // Preserve the original wash exactly when there is no concentration
    // change. A round trip through log2/exp2 can move a half-float by one ULP.
    if (concentration != 1.0) {
        float3 substrate = view.paper.rgb;
        float3 transmission = saturate(color / max(substrate, 1e-5));
        color = substrate * pow(transmission, max(0.12, concentration));
    }
    float relief = 1 + (0.036 * paper.z + 0.014 * paper.x) * view.textureInfo.x;
#ifdef CONTACT_PAPER
    if (view.points[45].w!=0) return float4(saturate(margin(color*relief,position.xy,paper)),1);
#endif
    return float4(saturate(color * relief), 1);
}
