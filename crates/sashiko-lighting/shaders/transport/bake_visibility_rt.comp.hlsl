#include "scene_access.hlsli"

// jobs[0] supplies the common capture origin. Each subsequent record is a
// receiver in this probe's influence box. The executor reserves two output
// vec4s per group; a negative first depth denotes an occluded receiver.
[numthreads(1, 1, 1)]
void main(uint3 group : SV_GroupID) {
    uint i = group.x;
    result[2*i] = -1.0;
    result[2*i+1] = 0.0;
    if (i == 0) return;
    Table t = table();
    float3 capture = jobs[0].p.xyz;
    Receiver site = jobs[i];
    float3 n = site.normal.xyz, p = site.p.xyz;
    float3 offset = p - capture;
    if (dot(offset, n) >= 0) return;
    float3 start = p + 0.002 * n;
    float3 delta = capture - start;
    float dist = length(delta);
    Hit hit;
    if (dist > 0.002 && trace_ray(t, start, delta / dist, dist - 0.002, true, hit)) return;
    float d = length(offset);
    float4 depths = 3.402823e38;
    if (d >= 0.001) {
        int2 base = int2(floor(float2((0.5 + atan2(offset.z,offset.x)/(2*PI))*128,
            acos(clamp(offset.y/d,-1.,1.))/PI*64) - 0.5));
        [unroll] for (uint k = 0; k < 4; k++) {
            int x = (base.x + int(k%2) + 128) % 128;
            int y = clamp(base.y + int(k/2),0,63);
            float lng = (2*PI)*((x+.5)/128.-.5), lat = PI*(y+.5)/64.;
            float3 ray = float3(cos(lng)*sin(lat),cos(lat),sin(lng)*sin(lat));
            if (trace_ray(t,capture,ray,3.402823e38,false,hit)) depths[k] = hit.dist;
        }
    }
    result[2*i] = depths;
}
