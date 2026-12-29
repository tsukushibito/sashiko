// The inner core bounds the peak independently of the outer window.
float falloff(float distance2, float invRadius2) {
    float radial=distance2*invRadius2;
    float w=saturate(1-radial*radial);
    float core=view.points[9].w;
    return w*w/max(distance2,core>0 ? core : 0.01);
}

float3 mapLight(float3 radiance, float key) {
    float3 rgb=max(0,radiance)*view.points[5].w;
    float m=max(rgb.x,max(rgb.y,rgb.z));
    if (m<=0 || m<=key) return rgb;
    float tail=1-key;
    float value=1-tail*tail/(m+1-2*key);
    return rgb*(value/m);
}
