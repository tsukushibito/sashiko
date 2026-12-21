// Upper bits are supplied only by the meadow grid. Lens-independent
// droplets use the longitudinal leaf coordinate, never screen position.
void meadow_water(inout Surface s,uint flags,float2 uv,float4 tangent,float3 world,float3 eye){
    float wet=float((flags>>10)&255u)/255.;
    if(wet<=0.)return;
    s.base_color*=1.-.19*wet;
    s.roughness=lerp(s.roughness,.21,.78*wet);
    s.transmission*=1.+.09*wet;
    uint seed=(flags>>18)&63u;
    if(seed==0u)return;
    float2 leaf=float2((frac(uv.x*16.)-.04)/.92,uv.y);
    float species=step(.5,uv.x);
    float2 grid=leaf*lerp(float2(1.,11.),float2(2.,31.),species);
    float2 cell=floor(grid);
    float h=frac(dot(cell,float2(.731,.378))+float(seed)*.31831);
    float2 offset=frac(grid)-(.28+.44*frac(float2(19.83,73.1)*h));
    offset.y*=lerp(2.25,3.1,species);
    float radius=(.095+.19*frac(23.17*h))*sqrt(wet);
    float2 q=offset/max(radius,.001);
    float bead=saturate((1.-dot(q,q))*5.)*smoothstep(h,h+.12,wet)*
        (1.-smoothstep(.86,1.98,length(world-eye)));
    float3 tilt=tangent.xyz*q.x+cross(s.normal,tangent.xyz)*tangent.w*q.y;
    s.normal=normalize(s.normal+tilt*(bead*1.42));
    s.roughness=lerp(s.roughness,.07,bead);
    s.base_color*=1.-.18*bead;
}
