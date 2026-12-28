// Single dielectric interface, air -> water. The incoming ray points away
// from the eye. Return unpolarized reflectance and the transmitted ray.
float dielectric(float3 ray,float3 n,float ior,out float3 transmitted) {
    float c=saturate(dot(-ray,n));
    float eta=rcp(ior);
    float t=sqrt(saturate(1.-eta*eta*(1.-c*c)));
    transmitted=eta*ray+(eta*c-t)*n;
    float2 f=(float2(c,ior*c)-float2(ior*t,t))/max(float2(c,ior*c)+float2(ior*t,t),1.e-6);
    return 0.5*dot(f,f);
}
float3 extinction(float3 clear_a,float3 clear_s,float3 silt_absorb,float3 silt_scatter,float mud) {
    return clear_a+clear_s+mud*(silt_absorb+silt_scatter);
}
float3 beer(float3 sigma,float distance_m) {
    return exp(-max(distance_m,0.)*sigma);
}
// A radiance ray leaves a scattering or diffuse substrate in water.
// Snell's law changes the projected solid angle at the exit interface.
// The Fresnel term alone would conserve flux but overstate radiance.
float leaving_transmission(float ior,float reflected) {
    return (1.-reflected)/(ior*ior);
}
