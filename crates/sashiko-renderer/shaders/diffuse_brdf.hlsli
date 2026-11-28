#ifndef SASHIKO_DIFFUSE_BRDF_HLSLI
#define SASHIKO_DIFFUSE_BRDF_HLSLI

// Return pi times the diffuse BRDF, including the dielectric energy split.
// rough is the effective diffuse roughness, independent of the specular lobe.
float3 diffuse_response(uint model, float rough, float3 albedo, float3 f0,
                        float nl, float nv, float nh, float vh, float fresnel_weight) {
    float3 transmission = (1.0 - f0) * (1.0 - fresnel_weight);
    if (model == 1u) {
        // Disney 2012. Its grazing factors include the diffuse boundary response.
        float edge = 2.0 * rough * vh * vh - 0.5;
        return albedo * (1.0 - f0) * (1.0 + edge * pow(1.0 - nl, 5.0))
            * (1.0 + edge * pow(1.0 - nv, 5.0));
    }
    if (model == 2u) {
        // Chan 2018 fit to Lambertian microfacets with dielectric F0 = .04.
        float a2 = max(pow(rough, 4.0), 1e-8);
        float g = saturate(log2(2.0 / a2 - 1.0) / 18.0);
        float smooth = (1.0 - 0.75 * pow(1.0 - nv, 5.0))
                     * (1.0 - 0.75 * pow(1.0 - nl, 5.0));
        float single = lerp(vh + fresnel_weight, smooth, saturate(2.2*g - 0.5));
        float retro = ((34.5*g - 59.0)*g + 24.5) * vh
                    * exp2(-max(73.2*g - 21.2, 8.9) * sqrt(nh));
        return albedo * ((1.0 - f0) / 0.96) * min(3.14159265, single + retro);
    }
    if (model == 3u) {
        // UE5.8 maps perceptual roughness onto the [0,.4] EON interval.
        float r = 0.4 * rough;
        float3 rho = albedo * (1.0 + 0.189468 * (1.0 - albedo) * r);
        float s = 2.0 * vh * vh - 1.0 - nv * nl;
        float a = 1.0 - r * (1.0 - 1.0/(1.5 - 2.0/(3.0*3.14159265)));
        float single = a * (1.0 + r * max(s / max(max(nv,nl),1e-6), s));
        float multiple = 1.0 - a * (1.0 + r * 0.262048 * (1.0 - nv));
        return transmission * rho * (single + rho * multiple);
    }
    return transmission * albedo;
}
#endif
