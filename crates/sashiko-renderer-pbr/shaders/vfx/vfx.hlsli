// Matrices are columns. NDC (-1,-1) is the top left of a Sashiko image.
cbuffer Camera : register(b0, space0) {
    float4 clip_from_world[4];
    float4 inverse_clip[4];
    float4 eye;         // w = world pass
    float4 dimensions;  // logical extent, batch count, pre-exposure
    float4 options;
    float4 aerosol;
    float4 sun_wind_x;
    float4 light_wind_z;
    float4 incident;
    float4 diffuse;
    float4 previous_clip[4]; // last accepted, unjittered camera
    float4 exposure;         // inverse display delta, shutter, rain sky radiance
};
struct Particle {
    float4 origin;   // position, size
    float4 axis;     // velocity, endpoint or normal, kind
    float4 color;
    float4 rect;
    float4 style;    // angle, stretch, softness, depth
    float4 misc;     // scroll, additive, reserved
};
struct Pixel {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    nointerpolation float4 origin : TEXCOORD1;
    nointerpolation float4 axis : TEXCOORD2;
    nointerpolation float4 color : TEXCOORD3;
    nointerpolation float4 rect : TEXCOORD4;
    nointerpolation float4 style : TEXCOORD5;
    nointerpolation float scroll : TEXCOORD6;
};
float4 project(float3 p) {
    return clip_from_world[0]*p.x + clip_from_world[1]*p.y + clip_from_world[2]*p.z + clip_from_world[3];
}
float2 unit(float2 v) { return dot(v,v)>1e-12 ? normalize(v) : float2(1,0); }
