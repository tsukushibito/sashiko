#include "froxel_grid.hlsli"
#include "virtual_shadow_math.hlsli"
StructuredBuffer<uint> candidates : register(t1,space0);
RWStructuredBuffer<uint> requests : register(u2,space0);

groupshared uint histogram[65];
groupshared uint counts[128];
groupshared uint boundary;
groupshared uint remainder;

// Every lane owns all four request words for one row of level 7. The
// clipmap is centred on the eye. Admit additional pages in expanding
// square rings, breaking ties in page order for stable cache ownership.
uint ring(uint x,uint y) {
    return uint(max(abs(int(x)-64),abs(int(y)-64)));
}

[numthreads(128,1,1)]
void main(uint y : SV_GroupIndex) {
    if (y<65u) histogram[y]=0u;
    GroupMemoryBarrierWithGroupSync();
    uint occupied = 0u;
    uint extra[4];
    [unroll] for (uint i=0u;i<4u;++i) {
        uint word = y*4u+i;
        uint surface = requests[7u*512u+word];
        occupied += countbits(surface);
        uint bits = candidates[word]&~surface;
        extra[i]=bits;
        while (bits!=0u) {
            uint x = i*32u+firstbitlow(bits);
            bits &= bits-1u;
            InterlockedAdd(histogram[ring(x,y)],1u);
        }
    }
    counts[y]=occupied;
    GroupMemoryBarrierWithGroupSync();
    if (y==0u) {
        uint used=0u;
        for (uint j=0u;j<128u;++j) used+=counts[j];
        uint budget = min(uint(max(fog_settings.z,0.)),VSM_CAPACITY-min(used,VSM_CAPACITY));
        uint r=0u;
        [loop] for (;r<65u;++r) {
            if (histogram[r]>budget) break;
            budget-=histogram[r];
        }
        boundary=r;
        remainder=budget;
    }
    GroupMemoryBarrierWithGroupSync();
    uint ties=0u;
    uint edge[4];
    [unroll] for (uint w=0u;w<4u;++w) {
        edge[w]=0u;
        uint bits=extra[w];
        while (bits!=0u) {
            uint bit=firstbitlow(bits);
            bits &= bits-1u;
            uint r=ring(w*32u+bit,y);
            if (r>=boundary) extra[w]&=~(1u<<bit);
            if (r==boundary) {
                edge[w]|=1u<<bit;
                ++ties;
            }
        }
    }
    counts[y]=ties;
    GroupMemoryBarrierWithGroupSync();
    uint rank=0u;
    if (ties>0u) for (uint row=0u;row<y;++row) rank+=counts[row];
    [unroll] for (uint j=0u;j<4u;++j) {
        uint bits=edge[j];
        while (bits!=0u && rank<remainder) {
            extra[j]|=1u<<firstbitlow(bits);
            bits&=bits-1u;
            ++rank;
        }
        requests[7u*512u+y*4u+j]|=extra[j];
    }
}
