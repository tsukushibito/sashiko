// Vulkan descriptors carry the range. Root SRVs and UAVs receive the same
// range from the validated Graph at b15, in bytes. No length comes from a
// scene uniform, an index, or a GPU counter.
#ifdef __spirv__
#define BYTE_SIZE(buffer, index, result) buffer.GetDimensions(result)
#define ARRAY_SIZE(buffer, index, stride, result) { uint unused; buffer.GetDimensions(result, unused); }
#else
cbuffer DescriptorSizes : register(b15, space0) {
    uint4 ranges0;
    uint last_range;
};
uint buffer_bytes(uint index) {
    return index == 4u ? last_range : ranges0[index & 3u];
}
#define BYTE_SIZE(buffer, index, result) result = buffer_bytes(index)
#define ARRAY_SIZE(buffer, index, stride, result) result = buffer_bytes(index) / (stride)
#endif

// The same stride aligns each group's read-only control block when shading.
// Words 0..2 are count, exclusive start and scatter cursor. Words 3..7
// describe the index range, lightmap, mesh stride and model transform.
static const uint GROUP_BYTES = 256u;
