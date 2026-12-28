#include "raster_vertex.hlsli"
#include "water_view.hlsli"

StructuredBuffer<float4> basins : register(t1);
#ifdef WATER_MOTION
// Previous accepted view (four columns), extent and active basin count,
// then four world-space water levels per vector. See water/motion.rs.
StructuredBuffer<float4> stages : register(t2);
#endif
struct SurfaceVertex {
    BISTRO_LOCATION(0) float4 bed : TEXCOORD0;
    BISTRO_LOCATION(1) float4 flow : TEXCOORD1;
};
struct Face {
    float4 position : SV_Position;
    BISTRO_LOCATION(0) float4 info : TEXCOORD0;
#ifdef WATER_SHORE
    BISTRO_LOCATION(1) float2 stage : TEXCOORD1;
#elif defined(WATER_MOTION)
    BISTRO_LOCATION(1) float4 prior : TEXCOORD1;
#endif
};
Face main(SurfaceVertex v) {
    Face f;
    bool channel = v.flow.w < 0.;
    uint id = (uint)clamp(v.flow.w,0.,16383.);
    float4 pond = basins[id];
    float y = channel ? v.bed.w : pond.x;
    bool valid = channel || (id < silt_s.w && isfinite(y));
    float depth = !channel && pond.w<0. ? -1. : y - v.bed.y;
#ifdef WATER_SHORE
    // Project the bed in XZ. A receding shore is evaluated against the
    // world's previous wet line, even after weeks off camera.
    float2 pos = (v.bed.xz-patch_time.xy)*(2.*patch_time.z);
#ifndef __spirv__
    pos.y = -pos.y;
#endif
    f.position = float4(pos,0.5,1.);
    float memory = channel ? depth : pond.y - v.bed.y;
    float stain = channel ? 1. : saturate(pond.z);
    f.info = float4(depth,memory,stain,0.);
    f.stage = float2(y,channel ? y:pond.y)-inspection.w;
#else
    f.position = project_vertex(water_clip,float3(v.bed.x,y,v.bed.z));
#ifdef WATER_MOTION
    // The river is stationary. Keep the camera vectors for it and the bed.
    valid = valid && !channel;
    float4 grid = stages[4];
    float old_y = stages[5+(id>>2)][id&3];
    bool wet_before = id<grid.z && old_y > -3.e38;
    old_y = wet_before ? old_y:y;
    float4 prev = stages[0]*v.bed.x + stages[1]*old_y + stages[2]*v.bed.z + stages[3];
    f.prior = float4((prev.xy+prev.ww)*grid.xy*0.5,prev.zw);
    // Carry clip W through perspective interpolation. The fragment
    // SV_Position.w convention differs between the two native backends.
    f.info = float4(depth,wet_before ? old_y-v.bed.y : -1.,f.position.w,0.);
#else
    // Stream turbidity is uniform. Reserve the negative range for the
    // strength of each solid's wake, interpolated over the same wet faces.
    f.info = float4(v.flow.xy*silt_a.w,depth,channel ? -1.-saturate(v.flow.z) : saturate(pond.w));
#endif
#endif
    if (!valid) f.position = float4(2.,2.,1.,1.);
    return f;
}
