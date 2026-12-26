// Matches sashiko_environment::WindField::uniforms. One field per displayed
// instant. Root coordinates stay absolute across page and LOD transitions.
struct WindField {
    float4 mean;
    float4 wave;
    float4 eddies;
    float4 basin;
    float4 channel;
    float4 source;
    float4 jet;
};

float3 wind_at(WindField w, float3 p) {
    float2 d = w.wave.xy;
    float crest = 0.5 + 0.5*cos(dot(d,p.xz)*w.wave.z + w.wave.w);
    float u = sin(p.x*0.31 + p.z*0.18 + w.eddies.x);
    float v = sin(p.z*0.53 - p.x*0.24 + w.eddies.y);
    float swirl = sin(p.y*0.35 + p.x*1.7 + p.z*1.3 + w.eddies.z);
    float2 flow = w.mean.xy + d*(w.mean.z*crest*crest*crest*crest)
        + float2(u+swirl*0.25,v-swirl*0.25)*w.mean.w;
    flow *= 1. + w.eddies.w*saturate(p.y*0.01);
    float2 delta = p.xz-w.basin.xy;
    float weight = smoothstep(0.,1.,1.-dot(delta,delta)*w.basin.z)*w.basin.w;
    flow += (flow*(w.channel.w-1.) + w.channel.xy*(dot(flow,w.channel.xy)
        *(w.channel.z-w.channel.w)))*weight;
    float3 r = p-w.source.xyz;
    return float3(flow.x,w.mean.w*swirl*0.18,flow.y)
        + w.jet.xyz*smoothstep(0.,1.,1.-dot(r,r)*w.source.w);
}

float2 wind_bend(WindField w, float3 root) {
    float2 v = wind_at(w,root).xz;
    return v*rsqrt(max(100.,dot(v,v)));
}

// Same world-space support and attenuation as Front::coverage.
float front_coverage(float base, float4 band, float2 xz) {
    float d = dot(xz,band.xy) + band.z;
    return saturate(base + band.w*smoothstep(0.,1.,1.-abs(d)));
}
