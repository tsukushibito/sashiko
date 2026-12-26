cbuffer View : register(b0, space0) {
    float4 inverse_clip[4];
    float4 old_clip[4];
    float4 aerosol; // single-scattering albedo, extinction at the eye (1/m)
    float4 options; // history, region count, aerosol scale height (0 disables air), molecular density
    float4 regions[224]; // 32 * (bounding sphere + 3 current inverse + 3 previous rows)
    float4 slab; // base, top, coverage, extinction
    float4 sun_wind_x;
    float4 light_wind_z;
    float4 eye;
    float4 incident; // upper-atmosphere sunlight / pi
    float4 diffuse;  // diffuse daylight / pi
    float4 rain_band;
#ifdef CELESTIAL_VIEW
    float4 bodies[24];
#endif
};
Texture2D<float> depth_map : register(t1, space0);
