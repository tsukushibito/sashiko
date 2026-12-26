struct Weights { float3 center; float3 dx; float3 dy; };

// Homogeneous edge functions give perspective weights directly, including
// a triangle straddling the near plane. No division by an individual w.
// Differentiate the normalized weights with the quotient rule, in pixels.
Weights weights_at(float4 a, float4 b, float4 c, float2 center, uint2 size) {
    float2 step = 2.0 / float2(size);
    float2 ndc = center * step - 1.;
    float3 w = float3(a.w,b.w,c.w);
    float3 x = float3(a.x,b.x,c.x) - ndc.x*w;
    float3 y = float3(a.y,b.y,c.y) - ndc.y*w;
    float3 edges = cross(x,y);
    float3 dx = cross(y,w)*step.x;
    float3 dy = cross(w,x)*step.y;
    float sum = edges.x+edges.y+edges.z;
    Weights r = (Weights)0;
    r.center.x = 1.;
    if (abs(sum) > 1.e-30) {
        r.center = edges/sum;
        r.dx = (dx - r.center*(dx.x+dx.y+dx.z))/sum;
        r.dy = (dy - r.center*(dy.x+dy.y+dy.z))/sum;
    }
    return r;
}
