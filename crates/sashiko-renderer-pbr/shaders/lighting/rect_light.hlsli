#ifndef SASHIKO_RECT_LIGHT
#define SASHIKO_RECT_LIGHT
// Real-Time Polygonal-Light Shading with Linearly Transformed Cosines,
// Heitz, Dupuy, Hill and Neubelt (SIGGRAPH 2016). Fit license: licenses/LTC.txt.
#include "ltc_fit.hlsli"

void ltc_coefficients(uint index, out float4 matrix, out float2 amplitude) {
    uint3 packed = LTC_FIT[index];
    float3 lo = f16tof32(packed & 65535u);
    float3 hi = f16tof32(packed >> 16);
    matrix = float4(lo.x, hi.x, lo.y, hi.y);
    amplitude = float2(lo.z, hi.z);
}

float rect_cosine_integral(float3 corners[4], float4 m) {
    // Clip the transformed polygon to the positive cosine hemisphere.
    // Four vertices can append at most six entries even for a malformed raw light.
    float3 clipped[6];
    uint count = 0;
    float3 previous = corners[3];
    previous = float3(m.x*previous.x + m.z*previous.z, previous.y, m.y*previous.x + m.w*previous.z);
    [unroll] for (uint i=0; i<4; ++i) {
        float3 p = corners[i];
        p = float3(m.x*p.x + m.z*p.z, p.y, m.y*p.x + m.w*p.z);
        if ((p.z > 0) != (previous.z > 0))
            clipped[count++] = unit_or(lerp(previous, p, previous.z / (previous.z-p.z)), 0);
        if (p.z > 0)
            clipped[count++] = unit_or(p, 0);
        previous = p;
    }
    if (count < 3) return 0;
    float sum = 0;
    float3 a = clipped[count-1];
    [loop] for (uint j=0; j<count; ++j) {
        float3 b = clipped[j];
        float3 axis = cross(a,b);
        float sine = length(axis);
        sum += axis.z * atan2(sine, clamp(dot(a,b),-1.0,1.0)) / max(sine,1e-12);
        a = b;
    }
    return saturate(abs(sum) / (2*PI));
}

// Relative geometry is shared by all lobes. The emission, range window and
// optional shadow are applied exactly once, after composing the responses.
struct RectGeometry { float3 d; float3 u; float3 h; };

float3x3 rect_basis(float3 n, float3 v) {
    float3 axis = abs(n.z)<0.9 ? float3(0,0,1) : float3(0,1,0);
    float3 t = unit_or(v-n*dot(n,v),normalize(cross(axis,n)));
    return float3x3(t, cross(n,t), n);
}

static const int RECT_PATCHES = 4;
float rect_patch(RectGeometry rect, float3x3 basis, int x, int y, out float3 center) {
    const int count = RECT_PATCHES;
    float3 u = rect.u, h = rect.h;
    center = rect.d + ((2.0*x+1.0)/count-1.0)*u + ((2.0*y+1.0)/count-1.0)*h;
    float3 du = u/count, dv = h/count;
    float3 patch[4] = {mul(basis,center-du-dv),mul(basis,center+du-dv),
                       mul(basis,center+du+dv),mul(basis,center-du+dv)};
    return rect_cosine_integral(patch,float4(1,0,0,1));
}

float3 rect_surface(RectGeometry rect, float3 n, float3 v, float3 f0, float f90,
                    float3 diffuse_color, float roughness, uint diffuse_model, float diffuse_roughness) {
    float3 d = rect.d, u = rect.u, h = rect.h;
    float nv = saturate(dot(n,v));
    float3x3 basis = rect_basis(n,v);
    float3 corners[4] = {mul(basis,d-u-h),mul(basis,d+u-h),mul(basis,d+u+h),mul(basis,d-u+h)};
    float2 uv = float2(saturate(roughness),sqrt(1-nv))*31;
    uint2 cell = min((uint2)uv,30u);
    float2 f = uv-cell;
    uint index = cell.y*32u+cell.x;
    float4 m0,m1,m2,m3;
    float2 a0,a1,a2,a3;
    ltc_coefficients(index,m0,a0);
    ltc_coefficients(index+1,m1,a1);
    ltc_coefficients(index+32,m2,a2);
    ltc_coefficients(index+33,m3,a3);
    float4 m = lerp(lerp(m0,m1,f.x),lerp(m2,m3,f.x),f.y);
    float2 amplitude = lerp(lerp(a0,a1,f.x),lerp(a2,a3,f.x),f.y);
    float diffuse = rect_cosine_integral(corners,float4(1,0,0,1));
    float specular = rect_cosine_integral(corners,m);
    float3 integrated = diffuse_color * (1.0 - f0) * diffuse;
    if (diffuse_model != 0u && diffuse > 0.0) {
        integrated = 0.0;
        // Integrate each patch with its exact clipped, cosine-weighted solid angle.
        const int count = RECT_PATCHES;
        [loop] for (int y=0; y<count; ++y) {
            [loop] for (int x=0; x<count; ++x) {
                float3 center;
                float weight = rect_patch(rect,basis,x,y,center);
                float3 l = unit_or(center,n), half_vector = unit_or(l+v,n);
                float vh = saturate(dot(v,half_vector));
                integrated += weight * diffuse_response(diffuse_model, diffuse_roughness, roughness,
                    diffuse_color, f0, saturate(dot(n,l)), nv, saturate(dot(n,half_vector)), vh, pow(1-vh,5.0));
            }
        }
    }
    return integrated + (f0*amplitude.x + (f90-f0)*amplitude.y)*specular;
}

#ifdef SASHIKO_GRAPH_LIGHTING
float3 rect_response(RectGeometry rect, float3 v, MaterialClosure p) {
    return rect_surface(rect, p.n, v, p.f0, p.f90, p.diffuse, p.rough, p.model, p.diffuse_rough);
}

// Transmission varies smoothly across a light. Evaluate it at the center;
// keep the narrow top lobe's independent LTC integral and normal.
float3 rect_coat(RectGeometry rect, float3 v, float3 base, float3 n, float w, float r) {
    float nl = saturate(dot(n,unit_or(rect.d,n))), nv = saturate(dot(n,v));
    return base * coat_transmission(nl,nv,w) + w * rect_surface(rect,n,v,0.04,1.,0.,r,0u,0.);
}

float3 rect_sheen(RectGeometry rect, float3 v, float3 base, float3 n, float3 tint, float r) {
    float nl = saturate(dot(n,unit_or(rect.d,n))), nv = saturate(dot(n,v));
    float3x3 basis = rect_basis(n,v);
    float integral = 0.;
    // Charlie is not a GGX lobe. Integrate it over the same clipped patches
    // as rough diffuse, undoing the cosine integral's 1/pi normalization.
    [loop] for (int y=0; y<RECT_PATCHES; ++y) {
        [loop] for (int x=0; x<RECT_PATCHES; ++x) {
            float3 center;
            float weight = rect_patch(rect,basis,x,y,center);
            float3 l = unit_or(center,n);
            float nh = saturate(dot(n,unit_or(l+v,n)));
            integral += weight * sheen_brdf(saturate(dot(n,l)),nv,nh,r);
        }
    }
    return base * sheen_transmission(nl,nv,tint) + tint * (PI * integral);
}
#endif
#endif
