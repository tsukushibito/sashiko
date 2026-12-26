#include "froxel_grid.hlsli"
Texture2D<float> opaque_depth : register(t1, space0);
#ifdef __spirv__
[[vk::image_format("rgba16f")]]
[[vk::ext_decorate(25)]]
#endif
RWTexture2D<float4> tile_depth : register(u0, space1);

SamplerState point_clamp : register(s2,space0);

// Each output needs the farthest depth over a 2 x 2 tile footprint for
// bilinear interpolation. Share the 9 x 9 half-shifted regions of an 8 x 8
// block. Round fractional boundaries outwards so no sky pixel can be lost.
groupshared float regions[81];

float region_depth(uint2 tile, uint2 size, float2 ratio) {
    uint2 lo = min(uint2(max(floor((float2(tile)-0.5)*ratio),0.)),size);
    uint2 hi = min(uint2(ceil((float2(tile)+0.5)*ratio)),size);
    float4 farthest = 0.;
    for (uint y=lo.y; y<hi.y; y+=2u) {
        for (uint x=lo.x; x<hi.x; x+=2u) {
            // A gather is centred between texels. Overlap the last pair on
            // odd sizes instead of sampling past the neighbouring region.
            uint2 at = min(uint2(x,y)+1u,max(hi-1u,lo+1u));
            farthest = max(farthest,opaque_depth.GatherRed(point_clamp,float2(at)/size));
        }
    }
    return max(max(farthest.x,farthest.y),max(farthest.z,farthest.w));
}

[numthreads(8,8,1)]
void main(uint2 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint2 tiles, size;
    tile_depth.GetDimensions(tiles.x,tiles.y);
    opaque_depth.GetDimensions(size.x,size.y);
    float2 ratio = float2(size)/float2(tiles);
    for (uint i=lane; i<81u; i+=64u) {
        uint2 tile = group*8u + uint2(i%9u,i/9u);
        regions[i] = region_depth(tile,size,ratio);
    }
    GroupMemoryBarrierWithGroupSync();
    uint2 pixel = group*8u + uint2(lane%8u,lane/8u);
    if (any(pixel>=tiles)) return;
    uint j = lane + lane/8u;
    float farthest = max(max(regions[j],regions[j+1u]),max(regions[j+9u],regions[j+10u]));
    float w = inverse_clip[2].w*farthest+inverse_clip[3].w;
    float z = farthest >= 1. ? 65504. : rcp(max(w,1.e-6));
    // Round conservatively when converting depth to half.
    tile_depth[pixel] = min(65504.,z*1.001);
}
