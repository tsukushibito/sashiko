// Exact binary16 codes in [8, 65504]. 32 displacements per RGB
// combination. 7^3 * 32 = 10976 codes, below the 13 * 1024 limit.
float packContact(float x, float3 fraction) {
    float3 q=floor(6*saturate(fraction)+0.5);
    float slot=32*dot(q,float3(1,7,49))+clamp(round(x*4)+16,0,31);
    return exp2(3+floor(slot/1024))*(1+frac(slot/1024));
}
uint contactCode(float value){
    // The exponent and the top ten significand bits of a normal float
    // carry the same code after the exact half-to-float conversion.
    return (asuint(value)-asuint(8.0))>>13;
}
float3 contactFraction(float value){
    uint k=contactCode(value)/32;
    return float3(k%7,(k/7)%7,k/49)/6.0;
}
