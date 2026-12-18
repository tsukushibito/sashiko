// Reconstruct the wind-deformed pair of cards in the original bin order.
// The ID pass has already applied coverage, silhouettes and temporal dither.
#include "world.hlsli"
#include "world_card.hlsli"
#include "pixel_list.hlsli"
#include "visible_slot.hlsli"
#include "barycentric.hlsli"
StructuredBuffer<Plant> instances : register(t1);

float4 corner(Plant plant, uint bin, uint layer, float x, float height) {
    float3 v = float3(x,height,asfloat(asuint(1.) | (layer<<2u) | bin));
    precise float4 clip = project(deform(plant,v,bin,eye_time.xyz,current_wind));
    return clip;
}

[numthreads(64,1,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    uint slot;
    uint4 header;
    uint2 p, size, id;
    if (!locate_pixel(tid.xy,slot,header,p,size,id)) return;
    uint bin = (id.y>>2u)&3u;
    uint layer = (id.y>>1u)&1u;
    uint index = ((id.x&1023u) | ((id.y>>4u)<<10u)) & (WORLD_CAPACITY-1u);
    Plant plant = instances[index];
    // Indices in world/rendering.rs are [0,1,2] and [2,1,3].
    bool upper = (id.y & 1u)!=0u;
    float4 a = corner(plant,bin,layer,-1.,float(upper));
    float4 b = corner(plant,bin,layer,1.,0.);
    float4 c = corner(plant,bin,layer,upper?1.:-1.,1.);
    Weights w = weights_at(a,b,c,float2(p)+0.5,size);
    float height = upper ? w.center.x+w.center.z : w.center.z;
    visible[slot].planes[0] = pack_color(float4(plant.albedo.rgb*light.rgb*(.42+.58*height),1.));
}
