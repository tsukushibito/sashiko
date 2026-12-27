// An isolated D3D12 vertex throughput comparison. Geometry and placement
// match the Studio L0 or the original close-up. All paths share one PS.
// 0 = expanded mesh, 1 = instance local geometry, 2 = build from local
// controls, 3 = one generated stream of every control + frame index.
struct Frame { float4 m[3]; };
struct Blade { float4 base; float4 span; float4 right; };
StructuredBuffer<Frame> frames : register(t0);
StructuredBuffer<Blade> blades : register(t1);
Texture2D<float4> pigment : register(t2);
SamplerState linearWrap : register(s0);
cbuffer Constants : register(b0) {
    uint frameOffset;
    uint controlOffset;
    float height;
    float orbit;
    float distanceRatio;
};

struct Input {
    float3 position : POSITION;
    float3 normal : NORMAL;
    float2 uv : TEXCOORD0;
    float4 tangent : TANGENT;
};
struct Interpolants {
    float4 clip : SV_Position;
    float3 normal : NORMAL;
    float4 tangent : TANGENT;
    float2 uv : TEXCOORD0;
};

float3 transformVector(Frame f, float3 x) {
    return float3(dot(f.m[0].xyz, x), dot(f.m[1].xyz, x), dot(f.m[2].xyz, x));
}
Input place(Input v, uint frame) {
    Frame f = frames[frame];
    float3 p = float3(f.m[0].w, f.m[1].w, f.m[2].w);
    v.position = transformVector(f, v.position) + p;
    float3 a = f.m[0].xyz, b = f.m[1].xyz, c = f.m[2].xyz;
    float3 n = normalize(float3(dot(cross(b,c),v.normal), dot(cross(c,a),v.normal),
                                dot(cross(a,b),v.normal)));
    float3 t = transformVector(f, v.tangent.xyz);
    v.normal = n;
    v.tangent.xyz = normalize(t-n*dot(n,t));
    return v;
}

Input generate(uint id, uint frame) {
#if TIP
    static const float2 grid[6] = {
        float2(-.38,0.),float2(.38,0.),float2(-.49,.41),
        float2(0.,.46),float2(.49,.41),float2(0.,1.)
    };
    float2 st=grid[id%6];
    Blade b=blades[controlOffset+id/6];
#elif CEDAR
    static const float2 grid[3] = {float2(-.5,0.),float2(.5,0.),float2(0.,1.)};
    float2 st=grid[id%3];
    Blade b=blades[controlOffset+id/3];
#else
    static const float2 grid[7] = {
        float2(-.15,0.),float2(.15,0.),float2(.45,.52),float2(.27,1.),
        float2(-.27,1.),float2(-.45,.52),float2(0.,.52)
    };
    float2 st=grid[id%7];
    Blade b=blades[controlOffset+id/7];
#endif
    uint tile=(uint)b.right.w;
#if MODE == 3
    frame=tile>>4;
    tile&=15;
#endif
    float s=st.x, t=st.y;
#if TIP
    // The original awl has two facets and a curved central ridge.
    float3 n=cross(normalize(b.right.xyz),normalize(b.span.xyz));
#else
    float3 n=normalize(cross(b.right.xyz,b.span.xyz));
#endif
    float3 side=normalize(b.right.xyz)+n*((t-.5)*b.base.w);
    float3 along=normalize(b.span.xyz)+n*(b.span.w*4.*(1.-2.*t));
    float3 center=b.span.xyz*t+n*(length(b.span.xyz)*4.*b.span.w*t*(1.-t));
#if TIP
    float3 tan=side+n*(s*.76);
    float offset=.38*abs(s);
#else
    float3 tan=side+n*(.17*(s<0.?-1.:1.));
    float offset=CEDAR || t==0. ? 0. : .17*abs(s);
#endif
    Input v;
    v.normal=normalize(cross(tan, along));
    v.tangent=float4(normalize(tan),-1.);
#if CEDAR
    float2 tex=float2(.5+s*.046875,.625-t*.25);
#else
    float2 tex=float2(.5+s,.976-.94*t);
#endif
    v.position=b.base.xyz+center+(side*s+n*offset)*length(b.right.xyz);
    v.uv=(float2(tile%4,tile/4)+tex)*.25;
    return place(v,frame);
}
Interpolants vs(
#if MODE < 2
    Input source,
#endif
    uint index:SV_VertexID, uint instance:SV_InstanceID) {
#if MODE == 0
    Input v=source;
#elif MODE == 1
    Input v=place(source,frameOffset+instance);
#else
    Input v=generate(index,frameOffset+instance);
#endif
    float3 center=float3(0.,height*(!TIP && distanceRatio<1.?.73:.5),0.);
    float3 eye=float3(sin(orbit)*.989,.147,cos(orbit)*.989);
    float3 right=float3(cos(orbit),0.,-sin(orbit));
    float3 up=cross(eye,right);
    float3 ray=v.position-center;
    float w=height*distanceRatio-dot(ray,eye);
    Interpolants o;
    o.clip=float4(dot(ray,right)*1.35,dot(ray,up)*2.4,w-.035,w);
    o.normal=v.normal;
    o.tangent=v.tangent;
    o.uv=v.uv;
    return o;
}
float4 ps(Interpolants input, bool front:SV_IsFrontFace):SV_Target {
    float4 col=pigment.Sample(linearWrap,input.uv);
    clip(col.a-.5);
    float3 n=normalize(input.normal)*(front?1.:-1.);
    float3 light=normalize(float3(.432,.723,.23));
    float lambert=dot(n,light);
    float rim=abs(dot(normalize(input.tangent.xyz),light));
    return float4(sqrt(max(col.rgb*(.42+max(lambert,-.58*lambert)+.18*rim),0.)),1.);
}
