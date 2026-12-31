// A single workgroup meters a stratified 32 x 32 grid, independent of render size.
Texture2D<float4> scene : register(t0, space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> target : register(u0, space1);
groupshared uint counts[64];
groupshared uint sums[64];

[numthreads(64,1,1)]
void main(uint lane : SV_GroupIndex) {
    counts[lane] = 0;
    sums[lane] = 0;
    GroupMemoryBarrierWithGroupSync();
    uint w, h;
    scene.GetDimensions(w,h);
    for (uint i = lane; i < 1024; i += 64) {
        float2 uv = (float2(i % 32, i / 32) + 0.5) / 32.0;
        float y = dot(scene.Load(int3(min(uint2(uv * uint2(w,h)), uint2(w-1,h-1)),0)).rgb,
                      float3(0.2126,0.7152,0.0722));
        if (y > 0 && y <= 65504.0) {
            float log_y = clamp(log2(y), -20.0, 16.0);
            uint bucket = min(63u, uint((log_y + 20.0) * (64.0 / 36.0)));
            float2 offset = 2.0 * uv - 1.0;
            uint weight = 1 + uint(3.0 * saturate(1.0 - dot(offset,offset)) + 0.5);
            InterlockedAdd(counts[bucket],weight);
            InterlockedAdd(sums[bucket],weight * uint((log_y + 20.0) * 1024.0 + 0.5));
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (lane == 0) {
        uint total = 0;
        for (uint j=0;j<64;j++) total += counts[j];
        float low = total * 0.1, high = total * 0.9, weighted = 0;
        // Use the bright shoulder for highlight protection, leaving out
        // isolated glints. Reuse the weighted histogram and its prefix walk.
        float shoulder = total * 0.98, bright = 0;
        uint prefix = 0;
        for (uint k=0;k<64;k++) {
            uint end = prefix + counts[k];
            float take = max(0.0,min(high,float(end))-max(low,float(prefix)));
            float top = max(0.0,min(shoulder,float(end))-max(high,float(prefix)));
            weighted += take * float(sums[k]) / max(1u, counts[k]);
            bright += top * float(sums[k]) / max(1u, counts[k]);
            prefix = end;
        }
        float log_mean = weighted / max(high-low, 0.0001) / 1024.0 - 20;
        float log_bright = bright / max(shoulder-high, 0.0001) / 1024.0 - 20;
        // .x targets middle gray; .z puts the 90–98% band at 0.5.
        target[uint2(0,0)] = float4(log2(0.18)-log_mean,total>0?1.:0.,-1.-log_bright,1.);
    }
}
