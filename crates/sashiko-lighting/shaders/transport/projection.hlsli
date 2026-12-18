// Corresponds to src/gpu/material.rs. Texture and instruction indices are
// generated on the CPU. The shader never executes instructions from the package.
float4 hit_uv(Table t, uint at, float4 a, float4 b, float4 c, float4 m, float2 bary) {
    float3 w = float3(1 - bary.x - bary.y, bary);
    float2 uv = float2(dot(w, float3(a.w,b.w,c.w)), dot(w,m.xyz));
    float2 second = 0;
    if (t.stride == 6)
        second = float2(dot(w,fetch(t,at+4).xyz), dot(w,fetch(t,at+5).xyz));
    return float4(uv,second);
}

uint map_base(Table t, float4 meta) {
    return t.texels + number(meta.z) + 65536 * number(meta.w);
}
float4 read_map(Table t, uint base, uint i, float4 uv) {
    float4 x = fetch(t, base + 2*i), y = fetch(t, base + 2*i + 1);
    uint flags = number(y.w);
    float3 p = float3((flags & 32) != 0 ? uv.zw : uv.xy, 1);
    return texture_color(t,x.w,float2(dot(x.xyz,p),dot(y.xyz,p)),flags);
}

bool covered(Table t, uint mat, float4 uv) {
    float4 coverage = fetch(t,mat);
    float cutoff = coverage.y;
    if (cutoff < 0) return true;
    float alpha = coverage.x;
    if (coverage.w >= 0) {
        uint selector = number(coverage.w);
        alpha *= read_map(t,map_base(t,fetch(t,mat+1)),selector/4,uv)[selector & 3];
    }
    return alpha >= cutoff;
}

struct Samples { float4 value[12]; };
float scalar_port(float4 rec, Samples maps) {
    uint selector = number(rec.w);
    return rec.x * (rec.w < 0 ? 1 : maps.value[min(selector/4,11u)][selector & 3]);
}
float3 color_port(float4 rec, Samples maps) {
    return rec.xyz * (rec.w < 0 ? 1 : maps.value[min(number(rec.w)/4,11u)].rgb);
}
struct Bounce {
    float3 diffuse;
    float ao;
    float3 emission;
};
Bounce transport_surface(Table t, uint mat, float4 uv) {
    float4 meta = fetch(t,mat+1);
    Bounce result = (Bounce)0;
    uint base = map_base(t,meta);
    uint count = min(number(meta.x),12u);
    Samples maps = (Samples)0;
    [loop] for (uint k=0; k<count; ++k) maps.value[k] = read_map(t,base,k,uv);
    uint at = base + 2 * count;
    Bounce live[8];
    [loop] for (uint op=0; op<min(number(meta.y),t.last); ++op) {
        float4 instruction = fetch(t,at++);
        uint code = number(instruction.x);
        if (code==4) {
            // Fully folded opaque projection, the only instruction in its stream.
            float4 value = fetch(t,at);
            result.diffuse = value.xyz;
            result.ao = value.w;
            result.emission = instruction.yzw;
            return result;
        }
        if (code==0) {
            float3 base_color = color_port(fetch(t,at),maps);
            float metal = scalar_port(fetch(t,at+1),maps);
            result.emission = color_port(fetch(t,at+2),maps);
            result.ao = lerp(1, scalar_port(fetch(t,at+3),maps), scalar_port(fetch(t,at+4),maps));
            float3 detail = color_port(fetch(t,at+5),maps);
            base_color *= lerp(1,detail,scalar_port(fetch(t,at+6),maps));
            result.diffuse = base_color * (1-metal);
            at += 7;
        } else {
            result = live[number(instruction.z)&7];
            float4 arg = fetch(t,at++);
            float weight = scalar_port(arg,maps);
            if (code==1) {
                Bounce other = live[number(instruction.w)&7];
                result.diffuse = lerp(result.diffuse,other.diffuse,weight);
                result.emission = lerp(result.emission,other.emission,weight);
                result.ao = lerp(result.ao,other.ao,weight);
            } else if (code==2) {
                result.diffuse *= lerp(1,0.96*0.96,weight);
                result.emission *= 1-0.04*weight;
            } else {
                float3 sheen = color_port(arg,maps);
                result.diffuse *= 1-0.25*max(sheen.r,max(sheen.g,sheen.b));
            }
        }
        live[number(instruction.y)&7] = result;
    }
    return result;
}
