#include "froxel_grid.hlsli"
Texture2D<float> bed_z : register(t1);

// Second level of the depth hierarchy. Reject whole 4x4 blocks before
// stepping through individual scene pixels on a possible hit.
float4 main(float4 p : SV_Position) : SV_Target0 {
    uint2 extent;
    bed_z.GetDimensions(extent.x,extent.y);
    uint2 start = uint2(p.xy)*4u;
    float lo=1., hi=0.;
    [unroll] for(uint j=0;j<4;++j) {
        [unroll] for(uint i=0;i<4;++i) {
            float z=bed_z.Load(int3(min(start+uint2(i,j),extent-1),0));
            lo=min(lo,z);
            hi=max(hi,z);
        }
    }
    float2 z=rcp(max(inverse_clip[2].w*float2(lo,hi)+inverse_clip[3].w,0.0000153));
    return float4(z,0.,1.);
}
