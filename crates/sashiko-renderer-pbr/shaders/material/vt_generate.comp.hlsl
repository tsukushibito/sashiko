// Verification-only page producer. Four planes encode global texel position,
// plane order, mip and revision. Adjacent gutters share the same function.
cbuffer Page : register(b0, space0) {
    uint4 key;   // page XY, mip, revision
    uint4 shape; // plane side, gutter, width and height in finest texels
};
#ifdef __spirv__
[[vk::image_format("rgba8")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<unorm float4> target : register(u0, space1);

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 size;
    target.GetDimensions(size.x, size.y);
    if (any(id.xy >= size)) return;
    uint plane = id.y / shape.x;
    uint2 cell = uint2(id.x, id.y % shape.x);
    uint2 source = key.xy * (shape.x - 2u * shape.y) + cell;
    uint2 texel = min(max(source, shape.y) - shape.y, max(shape.zw >> key.z, 1u) - 1u);
    uint4 value = uint4(texel, 32u * plane + key.z, 128u + key.w);
    target[id.xy] = float4(value & 255u) / 255.0;
}
