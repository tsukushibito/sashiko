// Integral of exp(-y/H) relative to the density at the eye. The horizontal
// limit is exactly the path length. Bound extrapolation below the valley.
float columnLength(float distance_m, float rise, float height) {
    float x = max(rise / max(height, 1.), -8.);
    if (abs(x) < 0.001) return distance_m*(1.-0.5*x);
    return distance_m*(1.-exp(-x))/x;
}

struct Air {
    float3 molecular;
    float3 mist;
};

Air daylight(float mu) {
    // Rayleigh and Henyey-Greenstein, both multiplied by pi because the
    // shared scene illuminance was divided by pi on the host.
    float rayleigh = (3./16.)*(1.+mu*mu);
#ifdef SASHIKO_FROXEL_GRID
    float g = fog_settings.x;
#else
    const float g = 0.83;
#endif
    float inv = rsqrt(1.+g*g-2.*g*mu);
    float mie = 0.25*(1.-g*g)*inv*inv*inv;
    Air air;
    air.molecular = incident.rgb*rayleigh + diffuse.rgb;
    air.mist = aerosol.rgb*(light_wind_z.rgb*mie + diffuse.rgb);
    return air;
}

// Approximate two ordered layers: thin local aerosols in front of the
// molecular column. In each layer L = source*(1-T) + background*T.
// Use the same transfer for depth hits, the open sky and cloud radiance.
float3 aerial_residual(Air air, float3 background, float elevation, float distance_m, bool sky, float local_m) {
    if (options.z<=0) return background;
    float molecules, particles;
    if (sky) {
        // Limit the grazing air mass to approximate planetary curvature.
        float up = max(elevation,0.);
        molecules = 8000.*rsqrt(up*up+0.001);
        particles = options.z*rsqrt(up*up+0.000016);
    } else {
        float rise = distance_m*elevation;
        molecules = columnLength(distance_m,rise,8000.);
        particles = columnLength(distance_m,rise,options.z);
    }
    float3 beta = float3(5.80,13.56,33.13)*1.e-6;
    float3 tr = exp(-beta*(options.w*molecules));
    // The local volume has already integrated the near aerosol column.
    if (local_m>0.) particles = max(0.,particles-columnLength(local_m,local_m*elevation,options.z));
    float tm = exp(-aerosol.w*particles);
    return lerp(air.mist,lerp(air.molecular,background,tr),tm);
}

float3 aerial(Air air, float3 background, float elevation, float distance_m, bool sky) {
    return aerial_residual(air,background,elevation,distance_m,sky,0.);
}
