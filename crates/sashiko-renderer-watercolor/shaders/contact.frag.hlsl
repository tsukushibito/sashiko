#include "view.hlsli"
#include "contactTag.hlsli"

Texture2D<float4> wash : register(t1);
Texture2D<float4> tags : register(t2);
Texture2D<float4> candidates : register(t5);
Texture2D<float> depth : register(t3);
SamplerState nearest : register(s4);

// Opposite taps cancel a planar slope. Fade across depth jumps so a
// foreground silhouette cannot outline a distant surface.
float valley(float2 uv, float2 offset, float z, float radius) {
    float a = z - eyeDepth(depth.SampleLevel(nearest, uv + offset, 0));
    float b = z - eyeDepth(depth.SampleLevel(nearest, uv - offset, 0));
    float gap = max(abs(a), abs(b)) / radius;
    return smoothstep(0.045, 0.31, (a + b) / radius) *
           (1.0 - smoothstep(0.62, 1.36, gap));
}

float4 recordAt(uint offset) {
    uint w,h;
    candidates.GetDimensions(w,h);
    return candidates.Load(int3(offset%w,offset/w,0));
}

// A broad sky cone, biased toward the incoming light. Project onto the
// capsule segment perpendicular to the cone axis. As the caster rises,
// its penumbra grows but its solid angle and maximum opacity decrease.
float visibilityLoss(float3 p, uint index) {
    float4 a=recordAt(index), b=recordAt(index+1), light=recordAt(index+2);
    // A negative fourth component selects a fixed soft footprint.
    if (a.w<0) {
        float3 q=(p-a.xyz)*b.xyz;
        float t=saturate(1-dot(q,q));
        return -a.w*t*sqrt(t);
    }
    float3 up=float3(0,1,0);
    float3 axis=normalize(up+light.xyz*(0.87*light.w));
    float3 v=a.xyz-p, segment=b.xyz-a.xyz;
    float3 tangent=segment-axis*dot(segment,axis);
    float t=saturate(-dot(tangent,v)/max(dot(tangent,tangent),1e-7));
    float3 d=v+segment*t;
    float h=dot(d,axis);
    float r=a.w;
    float gap=max(0,h-r);
    float spread=r*1.5+gap*0.78;
    float3 delta=d-axis*h;
    float falloff=1-smoothstep(4*r,6*r,length(d));
    float weight=saturate((d.y+0.26*r)/(0.55*r));
    return weight*falloff*exp2(-1.6*dot(delta,delta)/(spread*spread))/(1+gap/r);
}

float4 main(float4 position : SV_Position) : SV_Target0 {
    float2 uv = position.xy * view.pixel.xy;
    float4 color = wash.SampleLevel(nearest, uv, 0);
    float tag=tags.SampleLevel(nearest,uv,0).a;
    if (abs(tag)<8.0) return color;
    float3 eligible=contactFraction(abs(tag));
    float z = eyeDepth(depth.SampleLevel(nearest, uv, 0));
    float radius = view.light.w;
    float2 scale = float2(length(float3(view.c0.x, view.c1.x, view.c2.x)),
                          length(float3(view.c0.y, view.c1.y, view.c2.y)));
    float2 span = 0.5 * scale * radius / (view.range.z > 0.5 ? 1.0 : max(z, 1e-5));
    float shade = 0;
    [branch] if (view.shade.y > 0) {
    [unroll] for (int i = 0; i < 2; ++i) {
        float2 d = round(span * (i == 0 ? 0.31 : 0.73) / view.pixel.xy) * view.pixel.xy;
        float2 diag = round(d * 0.7071 / view.pixel.xy) * view.pixel.xy;
        shade += valley(uv, float2(d.x,0), z, radius) + valley(uv, float2(0,d.y), z, radius)
               + valley(uv, diag, z, radius) + valley(uv, float2(diag.x,-diag.y), z, radius);
    }
    }
    // Unproject visible receivers. The inverse occupies the light-space
    // rows in this pass only. Contacts are soft, axis-aligned ellipsoids.
    float2 ndc = uv * 2.0 - 1.0;
    float4 world = view.lightX * ndc.x + view.lightY * ndc.y +
                   view.lightZ * depth.SampleLevel(nearest,uv,0) + view.sun;
    float3 p = world.xyz / max(world.w, 1e-8);
    float cover = 0;
    float capsule=0;
    if (view.shade.x>0) {
        uint2 tile=min(uint2(position.xy*recordAt(0).xy),15u);
        uint2 spanInfo=uint2(recordAt(1+tile.x+16*tile.y).xy);
        [loop] for(uint j=0;j<spanInfo.y;++j){
            uint at=spanInfo.x+j;
            uint index=uint(recordAt(at/4)[at%4]);
            float loss=visibilityLoss(p,index);
            if(recordAt(index).w<0) cover=max(cover,loss);
            else capsule=max(capsule,loss);
        }
    }
    // Projected capsules block the indirect and local contributions
    // only. Neither overlap nor a second shape multiplies the loss.
    // Suppress the valley term inside a projected support. Clamp its
    // reach at viewport edges, where opposing depth taps are unreliable.
    float border=min(min(uv.x,1-uv.x)/span.x,min(uv.y,1-uv.y)/span.y);
    float valleyLoss=shade*0.125*view.shade.y*smoothstep(0.0,0.8,border);
    valleyLoss*=1-smoothstep(0.0,0.10,max(cover,capsule));
    color.rgb *= 1-view.light.rgb*max(cover*(tag<0 ? eligible : 1),max(valleyLoss,capsule)*eligible);
    return color;
}
