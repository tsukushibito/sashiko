// A finite cone from the visible receiver to one emitter. Measure
// segment distance in the perpendicular plane, then clip both ends.
float blockedLight(float3 p, float3 ray, float dist, float size, uint count) {
    float loss=0;
    [loop] for (uint j=0;j<count;++j) {
        float4 a=view.points[44-2*j];
        float3 s=view.points[45-2*j].xyz-a.xyz;
        float3 q=a.xyz-p;
        float3 tangent=s-ray*dot(s,ray);
        float t=saturate(-dot(q,tangent)/max(dot(tangent,tangent),1e-7));
        float3 v=q+t*s;
        float h=dot(v,ray);
        float r=a.w;
        float pen=0.42*r+size*max(0,h-r)/max(size,dist-h);
        float perpendicular=length(v-ray*h);
        float w=1-smoothstep(r-pen,r+pen,perpendicular);
        w*=saturate(h/r)*saturate((dist-h-r)/r);
        loss=max(loss,w*r/(r+0.4*pen));
    }
    return loss;
}
