float3 deform(Plant p, float3 v, uint bin, float3 eye, float wind) {
    float3 root=p.base_height.xyz;
    float2 side=float2(eye.z-root.z,root.x-eye.x);
    side=dot(side,side)>.00001?normalize(side):float2(1,0);
    uint layer=(asuint(v.z)>>2)&3u;
    // Two oblique cards. A plane perpendicular to a camera-facing card
    // would be edge-on at its pivot and contribute no visible silhouette.
    if ((bin&1u)==0)
        side=.819152*side+(layer==1?.573576:-.573576)*float2(-side.y,side.x);
    float width=p.width_sway_range_kind.x;
    float3 pos=root+float3(side.x*width*v.x,p.base_height.w*v.y,side.y*width*v.x);
    pos.x+=sin(wind+root.x*.53+root.z*.3)*p.width_sway_range_kind.y*v.y*v.y;
    return pos;
}
