// The same transported frame is used in the cull pass for attached leaves
// and by the tube vertices. See grass/blade.rs for the reference mesh.
struct SheathRing { float3 center,dir; float radius; };
SheathRing sheath_ring(float3 root,float3 tip,float width,float i,float count) {
    float t=max(0.,i-.5)/count;
    float3 d=tip-root;
    float len=sqrt(max(dot(d,d),1.e-20));
    float3 bow=(float3(0.,len,0.)-d*(d.y/len))*.16;
    SheathRing ring;
    ring.center=root+(d+bow*(1.-t))*t;
    ring.dir=normalize(d+bow*(1.-2.*t));
    ring.radius=width*(.5-.18*t*t);
    return ring;
}
float3 sheath_radial(float3 dir,float sector) {
    // Twelfths allow both sixths of a turn and quarter-turn cell rotations.
    float s,c;
    sincos(float(uint(sector+12.)%12u)*.5235987756,s,c);
    float3 v=float3(c,0.,s);
    return v-(dir+float3(0.,1.,0.))*(dot(v,dir)/(1.+dir.y));
}
