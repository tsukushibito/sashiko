#include "pixel_list.hlsli"
StructuredBuffer<VisiblePixel> pixels : register(t0,space0);
cbuffer Background : register(b1,space0) { float4 clear_color; }
#ifdef __spirv__
#define HALF_TARGET [[vk::image_format("rgba16f")]] [[vk::ext_decorate(25)]]
#define BYTE_TARGET [[vk::image_format("rgba8")]] [[vk::ext_decorate(25)]]
#else
#define HALF_TARGET
#define BYTE_TARGET
#endif
HALF_TARGET RWTexture2D<float4> hdr : register(u0,space1);
#if VIS_PLANES > 1
HALF_TARGET RWTexture2D<float4> normal : register(u1,space1);
HALF_TARGET RWTexture2D<float4> diffuse : register(u2,space1);
#endif
#if VIS_PLANES == 4
HALF_TARGET RWTexture2D<float4> specular : register(u3,space1);
#elif VIS_PLANES == 5
BYTE_TARGET RWTexture2D<float4> token : register(u3,space1);
HALF_TARGET RWTexture2D<float4> sun : register(u4,space1);
#endif

[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 size;
    hdr.GetDimensions(size.x,size.y);
    if (any(id.xy >= size)) return;
    uint entries;
    ARRAY_SIZE(pixels,0,PIXEL_BYTES,entries);
    uint address = id.y * size.x + id.x;
    uint slot = 0u;
    if (address < entries) slot = pixels[address].one_based_slot;
    bool hit = slot != 0u && slot <= entries;
    VisiblePixel data = (VisiblePixel)0;
    if (hit) data = pixels[slot-1u];
    hdr[id.xy] = hit ? unpack_color(data.planes[0]) : clear_color;
#if VIS_PLANES > 1
    normal[id.xy] = unpack_color(data.planes[1]);
    diffuse[id.xy] = unpack_color(data.planes[2]);
#endif
#if VIS_PLANES == 4
    specular[id.xy] = unpack_color(data.planes[3]);
#elif VIS_PLANES == 5
    token[id.xy] = unpack_color(data.planes[3]);
    sun[id.xy] = hit ? unpack_color(data.planes[4]) : float4(1.,0.,0.,0.);
#endif
}
