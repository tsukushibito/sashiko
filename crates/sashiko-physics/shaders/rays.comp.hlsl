// A prepared, serial-ordered stream of boxes and two-sided triangles.
// The scene binding is 16 + 4096*80 bytes, independent of the active grid.
struct Ray {
    float3 origin;
    uint filter;
    float3 delta;
    uint reserved;
};
struct Hit {
    float4 normal_fraction;
    uint4 index_pad;
};

ByteAddressBuffer scene : register(t0, space0);
StructuredBuffer<Ray> rays : register(t1, space0);
#ifdef __spirv__
[[vk::ext_decorate(25)]] // NonReadable
#endif
RWStructuredBuffer<Hit> results : register(u2, space0);

// Match collision::distance::covers_ray. Do not fuse one product into
// the subtraction: reversing a shared edge must negate its determinant.
float edge(float2 a, float2 b) {
    precise float e = a.x * b.y - a.y * b.x;
    return e;
}

float2 project_ray(float3 p, uint3 k, float2 shear) {
    precise float2 q = float2(p[k.x],p[k.y]) - shear * p[k.z];
    return q;
}

bool cast_triangle(Ray ray, float3 a, float3 b, float3 c, out float4 hit) {
    hit = 0;
    float3 n = normalize(cross(b - a, c - a));
    float v = dot(n, ray.delta);
    if (v == 0.0) return false;
    float time = dot(a - ray.origin, n) / v;
    if (time < 0.0 || time > 1.0) return false;
    float3 d = abs(ray.delta);
    uint z = d.y > d.x ? 1u : 0u;
    z = d.z > d[z] ? 2u : z;
    uint3 k = uint3((z + 1u) % 3u, (z + 2u) % 3u, z);
    float2 shear = float2(ray.delta[k.x], ray.delta[k.y]) / ray.delta[z];
    float2 pa = project_ray(a - ray.origin, k, shear);
    float2 pb = project_ray(b - ray.origin, k, shear);
    float2 pc = project_ray(c - ray.origin, k, shear);
    float3 e = float3(edge(pa,pb),edge(pb,pc),edge(pc,pa));
    hit = float4(v > 0.0 ? -n : n, time);
    return (all(e >= 0.0) || all(e <= 0.0)) && any(e != 0.0);
}

bool cast_box(Ray ray, uint base, float3 center, out float4 hit) {
    hit = 0;
    float3 offset = ray.origin - center;
    float3 extents = asfloat(scene.Load3(base + 16));
    float end = 1.0;
    [unroll] for (uint i = 0; i < 3; ++i) {
        float3 axis = asfloat(scene.Load3(base + 32 + 16 * i));
        float p = dot(offset, axis);
        float v = dot(ray.delta, axis);
        float e = extents[i];
        if (v == 0.0) {
            if (abs(p) > e) return false;
        } else {
            float side = v < 0.0 ? -e : e;
            float first = (-side - p) / v;
            if (first >= hit.w) hit = float4(v < 0.0 ? axis : -axis, first);
            end = min(end, (side - p) / v);
            if (end < hit.w) return false;
        }
    }
    return true;
}

[numthreads(64, 1, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    Ray ray = rays[tid.x];
    uint count = min(scene.Load(0), 4096u);
    Hit best;
    best.normal_fraction = float4(0, 0, 0, 2);
    best.index_pad = uint4(0xffffffffu, 0, 0, 0);
    [loop] for (uint i = 0; i < count; ++i) {
        uint base = 16 + 80 * i;
        uint4 header = scene.Load4(base);
        if ((ray.filter & header.w) == 0) continue;
        float3 a = asfloat(header.xyz);
        float4 h;
        bool found;
        if (header.w == 5) {
            found = cast_triangle(ray, a, asfloat(scene.Load3(base + 16)),
                                  asfloat(scene.Load3(base + 32)), h);
        } else {
            found = cast_box(ray, base, a, h);
        }
        if (found && h.w < best.normal_fraction.w) {
            best.normal_fraction = h;
            best.index_pad.x = i;
        }
    }
    results[tid.x] = best;
}
