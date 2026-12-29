// Optional box-shaped ambient gradient in normalized interior coordinates.
// The normal rows are fetched from the page in the vertex stage. Their
// unused draw xyz slots carry the volume and response for this fragment.
float3 volume(float3 p) { return (p-paint.n0.xyz)*paint.n1.xyz; }
float interior(float3 q) {
    float3 a = abs(q);
    return 1-smoothstep(1.02,1.16,max(max(a.x,a.y),a.z));
}
float occlusion(float3 p) {
    float3 q = volume(p);
    float side = smoothstep(0.52,1.0,abs(q.x));
    float top = smoothstep(0.18,0.9,q.y);
    float back = smoothstep(0.28,0.95,-q.z);
    return paint.n2.x * interior(q) * (0.16*side + 0.43*side*back + 0.51*top + 0.14*back);
}
float3 bounceLight(float3 p, float3 n) {
    float3 q=volume(p);
    float upper=saturate(0.5+0.5*n.y);
    float3 ground=paint.row2.yzw;
    float3 sky=float3(paint.row1.zw,paint.row2.x);
    float nearFloor=1;
    if (paint.n2.x==0 && paint.n1.x<0) {
        float3 height=abs(p.y-paint.n0.xyz);
        float h=min(height.x,min(height.y,height.z));
        nearFloor=1-smoothstep(0.0,1.0,h*paint.n1.y);
    }
    float3 e=lerp(ground*nearFloor,sky,upper);
    if (paint.n2.x>0.0) {
        float low=1-smoothstep(-1.0,-0.05,q.y);
        float side=1-abs(n.y);
        e=(e*0.32+ground*low*(0.32+side*1.65))*interior(q);
    }
    // A smooth local tint, no ray tracing or history. Back-facing
    // surfaces receive more of the tint than directly lit surfaces.
    float fill=view.points[3].w!=0 ? view.points[11].w : 0;
    if (paint.n2.y>0.0 || fill>0) {
        float support=paint.n2.x>0 ? (1-smoothstep(-1.0,-0.20,q.y))*interior(q) : nearFloor;
        // A horizontal support receives the broadest wash. Reduce its
        // reflected component on vertical and downward-facing surfaces.
        fill*=support*lerp(1.0, saturate(n.y), view.points[17].w);
        uint count=min(8u,uint(view.points[1].w));
        [loop] for(uint i=0;i<count;++i){
            float4 src=view.points[i*2];
            float3 d=src.xyz-p;
            float r=dot(d,d);
            float reach=saturate(1-r*src.w);
            float facing=saturate(dot(n,d)*rsqrt(max(1e-6,r)));
            float weight=view.points[3].w!=0 && view.points[7].w<2 ? min(1,falloff(r,src.w)) : reach*reach;
            float tint=paint.n2.y*weight*(1-0.72*facing)*lerp(nearFloor,1.0,upper*upper);
            e+=view.points[i*2+1].rgb*(tint+fill*reach*reach);
        }
    }
    return e;
}
