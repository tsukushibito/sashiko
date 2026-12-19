// Coverage-weighted water elevations. Four bilinear samples exactly cover
// a 4x4 cell. Never average an empty texel into the height itself.
Texture2D<float4> source : register(t0);
SamplerState linear_clamp : register(s1);

float4 main(float4 pixel : SV_Position) : SV_Target0 {
    uint w,h;
    source.GetDimensions(w,h);
    float2 uv=pixel.xy*4.;
    float2 texel=1./float2(w,h);
    return 0.25*(
        source.SampleLevel(linear_clamp,(uv+float2(-1,-1))*texel,0.)+
        source.SampleLevel(linear_clamp,(uv+float2( 1,-1))*texel,0.)+
        source.SampleLevel(linear_clamp,(uv+float2(-1, 1))*texel,0.)+
        source.SampleLevel(linear_clamp,(uv+float2( 1, 1))*texel,0.));
}
