// A leading crest and two slower capillaries from one impact. Accumulate
// slopes, local aeration and curvature, not full normal vectors.
float4 main(float4 position : SV_Position, float4 radial : TEXCOORD0) : SV_Target0 {
    float dist=length(radial.xy);
    float2 axis=radial.xy/max(dist,0.0001);
    float t=radial.z;
    bool foot=radial.w<0.;
    float radius=foot ? 0.074+0.85*t : 0.012+(0.17+0.11*saturate(abs(radial.w)*0.55))*t;
    // A boot does not strike a circular cross section. Break up the
    // initial crown, then let the outer waves become increasingly round.
    float shape=axis.x*axis.y;
    float fingers=sin(12.*axis.x+6.*axis.y)*cos(9.*axis.y-3.*axis.x);
    float offset=foot ? 0.068*shape+0.014*fingers : 0.002*shape;
    radius+=offset*(1.-t);
    float width=foot ? 0.106:0.034+0.013*saturate(abs(radial.w)*0.55);
    float k=(dist-radius)/width;
    float phase=k*5.4;
    float packet=smoothstep(-2.8,-0.65,k)*(1.-smoothstep(0.,0.98,k));
    float amp=abs(radial.w)*(1.-t)*(1.-t);
    float power=amp*packet*(foot ? 0.068:0.114);
    float crest=sin(phase)*power;
    // Air is entrained in only a few parts of a new crest. The trailing
    // waves are primarily changes in reflection and refraction.
    float air=foot ? 0.081*smoothstep(0.12,0.87,fingers) : 0.009;
    air*=smoothstep(-0.93,-0.22,k)*(1.-smoothstep(-0.22,0.3,k));
    return float4(crest*axis,amp*air*(1.-smoothstep(0.10,0.62,t)),cos(phase)*power*5.4/width);
}
