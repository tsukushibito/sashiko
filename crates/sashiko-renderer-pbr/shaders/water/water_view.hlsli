// World coordinates in metres. The near patch snaps by a single texel.
#ifndef WATER_VIEW
#define WATER_VIEW b0
#endif
cbuffer WaterView : register(WATER_VIEW) {
    row_major float4x4 water_clip;
    float4 patch_time;  // centre XZ, inverse side, animation seconds
    float4 weather;     // wind XZ, rain mm/h, stream turbidity
    float4 absorption;  // RGB, IOR
    float4 scattering;  // RGB, wave strength
    float4 silt_a;      // absorption RGB, current speed multiplier
    float4 silt_s;      // scattering RGB, number of live basin rows
    float4 terrain_uv;  // min XZ, inverse extent XZ
    float4 inspection;  // river and pool tokens, debug channel, camera Y
    float4 shore;       // capillary height on soil and gravel, ripple centre
    float4 substrate;   // detail scale, grain amplitude, chart enabled
    float4 optical_flags; // screen reflection, local XZ, inverse local scale
    float4 river_phase; // time weights for vertical displacement
};
