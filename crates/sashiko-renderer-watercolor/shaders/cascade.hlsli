Texture2D<float> detailDepth : register(t10);

// Both filters have one world-space footprint. Weight each tap by its
// distance from the continuous projected coordinate, including subtexels.
float filtered(float2 uv, float z, float cosine, bool nearMap) {
    float pixel = view.textureInfo.w;
    float zoom = nearMap ? paint.row0.y : 1.0;
    float radius = paint.row1.x * zoom;
    float bias = (0.55 + 1.4 * (1 - saturate(cosine))) * pixel / zoom;
    float2 grid = uv / pixel - 0.5;
    float2 center = floor(grid + 0.5);
    float stepSize = max(1.0, floor(radius * 0.55 + 0.5));
    float coverage = 0.0, total = 0.0;
    [unroll] for (int j = -2; j <= 2; ++j) {
        [unroll] for (int i = -2; i <= 2; ++i) {
            float2 pos = center + float2(i,j) * stepSize;
            float2 tap = (pos + 0.5) * pixel;
            float2 d = (pos - grid) / max(1.01, radius);
            float w = saturate(1.0 - dot(d,d));
            float value = nearMap ? detailDepth.SampleLevel(pointClamp,tap,0)
                                  : shadowMap.SampleLevel(pointClamp,tap,0);
            coverage += value + bias < z ? w*w : 0.0;
            total += w*w;
        }
    }
    return coverage / max(0.001,total);
}

float castShadow(float3 world, float cosine) {
    if (view.sun.w <= 0) return 0;
    float4 p = float4(world, 1.0);
    float3 q = float3(dot(view.lightX,p),dot(view.lightY,p),dot(view.lightZ,p));
    float inside = saturate((1 - max(abs(q.x),abs(q.y))) * 20);
    if (inside == 0 || q.z < 0 || q.z > 1) return 0;
    float2 local = q.xy * paint.row0.y + paint.row0.zw;
    float blend = smoothstep(0, paint.row1.y, 1 - max(abs(local.x),abs(local.y)));
    float farShade = 0, nearShade = 0;
    [branch] if (blend < 1) farShade = filtered(0.5*q.xy+0.5,q.z,cosine,false);
    [branch] if (blend > 0) nearShade = filtered(0.5*local+0.5,q.z,cosine,true);
    return saturate(inside * view.sun.w * lerp(farShade,nearShade,blend));
}
