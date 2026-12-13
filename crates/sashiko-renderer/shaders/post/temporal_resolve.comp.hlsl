// Scene-linear opaque RGB. History alpha is positive linear view depth in metres.
// Motion = previous pixel - current pixel, expected previous depth, current depth.
Texture2D<float4> scene : register(t0, space0);
Texture2D<float4> motion_depth : register(t1, space0);
Texture2D<float4> history : register(t2, space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> result : register(u0, space1);

int2 size_of(Texture2D<float4> input_image) {
    uint width, height, mips;
    input_image.GetDimensions(0, width, height, mips);
    return int2(width, height);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint width, height;
    result.GetDimensions(width, height);
    if (id.x >= width || id.y >= height) return;
    int2 p = int2(id.xy);
    int2 end = size_of(scene) - 1;
    float3 color = scene.Load(int3(min(p, end), 0)).rgb;
    float4 motion = motion_depth.Load(int3(min(p, size_of(motion_depth) - 1), 0));
    float2 previous = float2(p) + motion.xy;
    int2 last = size_of(history) - 1;
    if (motion.z > 0 && motion.w > 0 && all(previous >= 0) && all(previous <= float2(last))) {
        // Reject each bilinear tap independently before filtering across a silhouette.
        int2 base = clamp(int2(floor(previous)), 0, last);
        float2 f = frac(previous);
        float3 sum = 0;
        float weight = 0;
        [unroll] for (int y = 0; y <= 1; ++y) {
            [unroll] for (int x = 0; x <= 1; ++x) {
                float4 tap = history.Load(int3(min(base + int2(x, y), last), 0));
                if (tap.a > 0 && abs(tap.a - motion.z) <= max(0.01, motion.z * 0.01)) {
                    float w = (x ? f.x : 1 - f.x) * (y ? f.y : 1 - f.y);
                    sum += w * tap.rgb;
                    weight += w;
                }
            }
        }
        if (weight > 0) {
            float3 low = color, high = color;
            [unroll] for (int j = -1; j <= 1; ++j) {
                [unroll] for (int i = -1; i <= 1; ++i) {
                    float3 sample_rgb = scene.Load(int3(clamp(p + int2(i, j), 0, end), 0)).rgb;
                    low = min(low, sample_rgb);
                    high = max(high, sample_rgb);
                }
            }
            float3 previous_color=(sum / weight)*scene.Load(int3(min(p,end),0)).a;
            float speed=smoothstep(1.,24.,length(motion.xy));
            float confidence=1.-0.65*speed;
            color=lerp(color,clamp(previous_color,low,high),0.875*weight*confidence);
        }
    }
    result[p] = float4(color, motion.w);
}
