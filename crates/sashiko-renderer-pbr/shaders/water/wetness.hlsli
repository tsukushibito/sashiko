struct Margin {
    float saturation;
    float film;
    float dark;
    float sheen;
};

// A rising wave washes the wall; the crest envelope remains briefly
// exposed as water retreats. Both heights are world-space and use the
// same displaced sheet as the water depth pass. Ordinary banks and ponds
// retain their independent capillary/soil response.
float2 rock_film(float3 p,float d) {
    float2 uv=(p.xz-patch_time.xy)*patch_time.z+0.5;
    float4 bank=shoreline.SampleLevel(linear_clamp,uv,0.);
    if(min(bank.y,bank.w)<0.999)return 0.;
    float lift=bank.z-bank.x;
    float height=p.y-inspection.w-bank.x;
    float weight=smoothstep(0.001,0.012,lift)*(1.-smoothstep(6.,7.7,d));
    if(height< -0.004 || height>lift+0.017 || weight<=0.)return 0.;
    float2 stone=p.xz+p.y*float2(0.64,-0.29);
    float pores=0.012*(pockets(stone*43.)-0.5)+0.005*(pockets(stone*144.)-0.5);
    float stain=1.-smoothstep(lift*0.47,lift+0.010,height+pores);
    float gloss=1.-smoothstep(0.002,0.015+lift*0.28,height+0.52*pores);
    return float2(stain,gloss)*weight;
}
float grain_relief(float2 xz,float4 chart,float distance_m){
    float2 uv=chart.xy+xz*substrate.xy;
    float relief=grains.SampleLevel(tiling,uv,clamp(log2(max(distance_m,0.5)*2.),0.,5.)).b;
    // The chart's visibility/height channel rises towards a grain's crown.
    return (relief-0.68)*substrate.z;
}
Margin capillary(float3 p,float distance_m) {
    float2 uv=(p.xz-terrain_uv.xy)*terrain_uv.zw;
    float4 soil=soil_state.SampleLevel(linear_clamp,float2(uv.x,1.-uv.y),0.).abgr;
    Margin m;
    m.saturation=soil.r;
    m.film=soil.g;
    m.dark=m.sheen=0.;
    float2 square=(p.xz-patch_time.xy)*patch_time.z+0.5;
    float2 weight=saturate((min(square,1.-square))*16.);
    if(weight.x*weight.y<=0.)return m;
    // Limit wetting to the ground. Avoid a dark band across an unrelated
    // tree trunk, rock, or skin when a foreground object covers the bank.
    float ground=land.SampleLevel(linear_clamp,uv,0.).w;
    float near_bed=1.-smoothstep(0.045,0.17,abs(ground-p.y));
    if(near_bed<=0.)return m;
    float4 bank=shoreline.SampleLevel(linear_clamp,square,0.);
    float4 close=near_bank.SampleLevel(linear_clamp,square,0.);
    float4 far_bank=outer_bank.SampleLevel(linear_clamp,square,0.);
    if(max(far_bank.y+far_bank.w,max(close.y+close.w,bank.y+bank.w))<0.00001)return m;

    float4 chart=substrate.w>0. ? bank_chart.SampleLevel(linear_clamp,uv,0.):float4(0,0,0.35,1);
    float gravel=saturate(chart.b);
    float reach=lerp(shore.x,shore.y,gravel);
    float grain=grain_relief(p.xz,chart,distance_m);
    float h=p.y-inspection.w+grain;
    float4 coverage=bank+0.5*close+0.14*far_bank;
    // Recover both weighted elevations. Distance and height constrain
    // capillary rise independently. In particular a high, dry lip cannot
    // inherit the wetness of a channel just across it.
    float2 height=h-coverage.xz/max(coverage.yw,0.00001);
    float2 spread=saturate(1.-exp(-4.0*bank.yw-3.0*close.yw-6.8*far_bank.yw));
    float active=(1.-smoothstep(0.10*reach,reach,height.x))*spread.x;
    float memory=max(max(bank.w,close.w),far_bank.w);
    float history=(1.-smoothstep(-0.01,reach*0.75,height.y))*spread.y*sqrt(memory);
    float damp=max(active,history*chart.w);
    float film=(1.-smoothstep(0.,0.031,height.x))*saturate(2.*bank.y+1.5*close.y);
    film=max(film,history*history*history*0.14);
    float influence=weight.x*weight.y*near_bed;
    m.dark=influence*damp*(1.-soil.r*0.94);
    m.sheen=influence*film*(1.-soil.g*0.75);
    m.saturation=max(soil.r,damp*influence);
    m.film=max(soil.g,film*influence);
    return m;
}
