#ifndef SASHIKO_FROXEL_GRID
#define SASHIKO_FROXEL_GRID
#ifndef FROXEL_VIEW
#define FROXEL_VIEW b0, space0
#endif
cbuffer FroxelView : register(FROXEL_VIEW) {
    float4 inverse_clip[4];
    float4 old_clip[4];
    float4 aerosol;
    float4 options;       // history exposure ratio, reserved, scale height, molecule density
    float4 slab;
    float4 sun_wind_x;
    float4 light_wind_z;
    float4 eye;
    float4 incident;
    float4 diffuse;
    float4 fog_grid;      // tiles x,y, layer count, linear view depth in metres
    float4 fog_settings;  // HG g, volume count, VSM budget, temporal sampling
    float4 fog_fill;      // ambient cd/m2, pre-exposure
    float4 fog_frame;     // local lights, temporal AA, sunlight history weight, reserved
    float4 rain_band;
#ifdef CELESTIAL_VIEW
    float4 bodies[24];
#endif
};

// Logarithmic intervals include the camera at boundary zero. The shift
// avoids a near-plane singularity and keeps the first slices useful.
static const float FOG_LOG_RANGE = 4.392317423; // log2(21)
float fog_depth(float layer) {
    return fog_grid.w * 0.05 * (exp2(layer * (FOG_LOG_RANGE / fog_grid.z)) - 1.);
}
float fog_layer(float depth) {
    return log2(1.+20.*saturate(depth / fog_grid.w)) * (fog_grid.z / FOG_LOG_RANGE);
}
uint2 fog_offset(uint slice, uint2 grid) {
    return uint2(slice & 7u, slice >> 3u) * grid;
}
float2 fog_uv(float2 uv, uint slice) {
    float2 p = clamp(uv * fog_grid.xy, 0.5, fog_grid.xy - 0.5);
    float2 size = fog_grid.xy * float2(8., fog_grid.z * 0.125);
    return (p + fog_offset(slice,uint2(fog_grid.xy))) / size;
}
float3 fog_ray(float2 uv) {
    float2 ndc = uv * 2. - 1.;
    float4 p = inverse_clip[0]*ndc.x + inverse_clip[1]*ndc.y + inverse_clip[2] + inverse_clip[3];
    return p.xyz - p.w*eye.xyz;
}
float fog_phase(float mu) {
    float g = fog_settings.x;
    float inv = rsqrt(max(1.+g*g-2.*g*clamp(mu,-1.,1.),1.e-5));
    // HG times pi. The camera's sunlight is already divided by pi.
    return 0.25 * (1.-g*g) * inv * inv * inv;
}
#endif
