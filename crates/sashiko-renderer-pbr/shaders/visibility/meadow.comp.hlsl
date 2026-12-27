#include "environment.hlsli"
// 128 pages per stand. Tickets are local to each representation, so
// distant blades cannot consume the space reserved for nearby leaves.
struct Blade { float4 p,q,r,axis,meta,state; };
#ifdef RESET
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<float4> zero_rows : register(u3);
#ifdef __spirv__
[[vk::ext_decorate(25)]]
#endif
RWStructuredBuffer<uint> counts : register(u4);
[numthreads(64,1,1)]
void main(uint i:SV_DispatchThreadID) {
    [unroll] for(uint lane=0;lane<6;lane++) zero_rows[i+lane*491520u]=0.;
    if(i<580u) counts[i]=0u;
}
#else
cbuffer Meadow : register(b0) {
    float4 eye_focal;
    float4 right_width;
    float4 up_height;
    float4 front_time;
    float4 field_rect;
    float4 controls;
    WindField wind;
    float4 reuse;
    float4 crownInfo;
    float4 treeRows[16];
    WindField last_wind;
};
Texture2D<float4> field : register(t1);
Texture2D<float4> atlas : register(t2);
#ifndef BUDGET
// The first 20 words are the snapped world origin, wetness and three
// pairs of species profiles. Two species share each 8-byte texel.
StructuredBuffer<uint> contacts : register(t6);
float4 response_cell(int2 c,uint n,uint base,uint species) {
    uint2 uv=uint2(clamp(c,0,int(n)-1));
    uint bits=contacts[base+2u*(uv.y*n+uv.x)+species];
    return float4(float(int(bits<<24)>>24)/127.,float(int(bits<<16)>>24)/127.,
                  float((bits>>16)&255u)/255.,float(bits>>24)/255.);
}
float4 sample_contact(float2 wp,uint species) {
    float2 offset=wp-asfloat(uint2(contacts[0],contacts[1]));
    float edge=max(abs(offset.x),abs(offset.y));
    if (edge>=25.) return 0.;
    bool closeRange=edge<3.87;
    uint n=closeRange ? 128u:64u;
    uint base=closeRange ? 20u:32788u;
    float2 cell=offset*(closeRange ? 16.:1.25)+float(n)*.5-.5;
    int2 p=int2(floor(cell));
    float2 f=frac(cell);
    float4 a=lerp(response_cell(p,n,base,species),response_cell(p+int2(1,0),n,base,species),f.x);
    float4 b=lerp(response_cell(p+int2(0,1),n,base,species),response_cell(p+1,n,base,species),f.x);
    return lerp(a,b,f.y);
}
float3 bend_organ(float3 pt,float3 pivot,float2 slope,float sag) {
    float3 d=pt-pivot;
    float height=max(0.,d.y);
    float3 moved=d+float3(slope.x*height,-height*sag,slope.y*height);
    return pivot + moved*sqrt(max(1.e-12,dot(d,d))/max(1.e-12,dot(moved,moved)));
}
RWStructuredBuffer<Blade> blades : register(u3);
StructuredBuffer<uint> decisions : register(t5);
#else
RWStructuredBuffer<uint> decisions : register(u5);
#endif
RWStructuredBuffer<uint> counts : register(u4);
float4 site(uint i) { return field.Load(int3(i&2047u,(i>>11)&16383u,0)); }
float4 data(uint i) { return atlas.Load(int3(i&2047u,(i>>11)&16383u,0)); }
// The coverage test and interpolation use the original ordered corners.
// Stride zero contains raw triangles, one stores an axis-aligned quad,
// and larger values are vertex rows of a shared grid.
struct GroundCell {
    uint first, count, stride;
    float4 xz, heights;
};
bool sample_face(float2 p, GroundCell cell, uint face, float eps, out float height) {
    uint first = cell.first, stride = cell.stride;
    float3 a, b, c;
    if (stride == 1u) {
        float4 xz = cell.xz;
        float4 y = cell.heights;
        float3 left = float3(xz.x, y.z, xz.w);
        float3 right = float3(xz.z, y.y, xz.y);
        a = face == 0u ? float3(xz.x, y.x, xz.y) : right;
        b = left - a;
        c = (face == 0u ? right : float3(xz.z, y.w, xz.w)) - a;
    } else {
        uint3 corners = first + 3u * face + uint3(0, 1, 2);
        if (stride > 1u) {
            uint quad = face >> 1;
            uint base = first + quad + quad / (stride - 1u);
            corners = base + ((face & 1u) == 0u
                ? uint3(0, stride, 1) : uint3(1, stride, stride + 1));
        }
        a = site(corners.x).xyz;
        b = site(corners.y).xyz - a;
        c = site(corners.z).xyz - a;
    }
    float det=b.z*c.x-b.x*c.z;
    float2 d=p-a.xz;
    float2 uv=float2(d.y*c.x-d.x*c.z,d.x*b.z-d.y*b.x)/det;
    height=a.y+dot(uv,float2(b.y,c.y));
    return all(uv>=-eps) && uv.x+uv.y<=1.+eps;
}
float height_at(float2 p,float fallback) {
    float4 layout=site(0);
    float4 header=site(1);
    float2 grid=(p-layout.xy)/max(layout.z,.0001);
    float2 cell=floor(grid);
    if(any(cell<0.) || any(cell>=float2(layout.w,header.x))) return fallback;
    float4 range = site(2u + uint(cell.y) * uint(layout.w) + uint(cell.x));
    GroundCell patch = (GroundCell)0;
    if (range.w != 0.) {
        // Only emitted for bit-exact grid corners. Never interpret a
        // height as an index, even when a corner is below sea level.
        patch.xz = layout.xyxy + float4(cell, cell + 1.) * layout.z;
        patch.heights = range;
        patch.stride = 1u;
        patch.count = 2u;
    } else {
        patch.first = uint(range.x);
        patch.count = min(uint(range.y), 160u);
        patch.stride = uint(range.z);
        if (patch.stride == 1u) {
            patch.xz = site(patch.first);
            patch.heights = site(patch.first + 1u);
        }
    }
    uint count = patch.count;
    // Uniform detail cells store row-major quad pairs. Treat their
    // index as a hint only. At seams, in fans, and on the shared edge
    // retain the original ordered triangle test and its tolerance.
    uint n=count==128u ? 8u:(count==32u ? 4u:(count==8u ? 2u:1u));
    float2 local=frac(grid)*float(n);
    uint2 sub=min(uint2(local),n-1u);
    uint guess=2u*(sub.y*n+sub.x)+(frac(local.x)+frac(local.y)>1. ? 1u:0u);
    float y;
    if(guess<count && sample_face(p,patch,guess,-.00001,y)) return y;
    [loop] for(uint i=0;i<count;++i) {
        if(sample_face(p,patch,i,.000001,y)) return y;
    }
    return fallback;
}
float2 rotate2(float2 p,float2 turn) { return float2(dot(p,turn),dot(p,float2(-turn.y,turn.x))); }
float3 place(float3 p,float2 shift,float2 turn,float3 origin,float scale,float h,float2 shear) {
    return origin+float3(rotate2((p.xz-shift)*scale,turn),p.y*h).xzy+float3(shear.x,0.,shear.y)*p.y;
}
static const uint boundary[11]={0,12,20,22,30,33,34,58,90,104,128};
#ifndef BUDGET
#include "meadow_collar.hlsli"
uint granted(uint bin,uint demandIndex,uint count,bool nearRoot,uint patches) {
    uint capacity=(boundary[bin+1]-boundary[bin])*(field_rect.z<0. ? 3072u:1024u);
    uint closest=counts[demandIndex];
    uint demand=nearRoot ? closest:counts[demandIndex+30u];
    if(!nearRoot) capacity-=min(closest,capacity);
    // Reserve one group per nonempty distant patch when they all fit.
    // Both transition levels contribute to the corresponding counters.
    // Near bins (patches == 0) use the original proportional split.
    uint reserve=uint(patches>0u && patches<=capacity && count>0u);
    uint used=reserve*patches;
    float fraction=float(capacity-used)/float(max(demand-used,1u));
    return demand>capacity ? reserve+uint(float(count-reserve)*fraction) : count;
}
// The footprint used to select LOD also controls normal filtering. Quantize
// once per cell. 60 fits in six bits without creating a NaN in the header.
uint canopy_weight(float3 center) {
    float d=length(center-eye_focal.xyz)/max(.01,eye_focal.w);
    return uint(round(60.*smoothstep(3.5,16.,d)));
}
float4 clip_margin(float3 pt) {
    float3 d=pt-eye_focal.xyz;
    float z=dot(d,front_time.xyz);
    // Leave room for subpixel jitter and evaluation error. The camera
    // uses the same basis for both depth and shaded draws.
    float2 halfSize=z*float2(right_width.w,up_height.w);
    float2 projected=float2(dot(d,right_width.xyz),dot(d,up_height.xyz));
    return float4(halfSize+projected,halfSize-projected);
}
// The atlas ends with four float4 rows per shoot. Each active tree
// receives the identical wind-sheared transform and LOD rank as its wood.
// Page 384..479: four banks of 24. Counters 480..575 are not page counts.
void emit_shoot(uint job) {
    uint n=uint(crownInfo.x);
    if(job>=n*uint(crownInfo.y)) return;
    uint tree=job/n;
    uint id=job-tree*n;
    uint aw,ah;
    atlas.GetDimensions(aw,ah);
    uint rows=(4u*n+2047u)/2048u;
    if(aw!=2048u || ah<rows) return;
    uint first=(ah-rows)*2048u+id*4u;
    float4 base=data(first), bud=data(first+1u), up=data(first+2u);
    float4 x=treeRows[tree*4u],y=treeRows[tree*4u+1u],z=treeRows[tree*4u+2u];
    float4 info=treeRows[tree*4u+3u];
    float3x3 basis=float3x3(x.xyz,y.xyz,z.xyz);
    float3 p=mul(basis,base.xyz)+float3(x.w,y.w,z.w);
    float3 stem=mul(basis,bud.xyz);
    float3 mid=p+.5*stem;
    float arc=base.w*info.x;
    float slack=(.6*length(stem)+1.8*arc+.025)*(1.+max(right_width.w,up_height.w));
    if(any(clip_margin(mid)<-slack)) return;

    // A stable per-bud offset breaks up LOD rings. Both grids evaluate
    // the same prefix of pairs. Thin continuously BEFORE dropping a grid.
    float seed=frac(float(id)*.61803399);
    float d=length(mid-eye_focal.xyz)/max(.001,info.x)*lerp(.91,1.09,seed);
    uint tier=d<.5?0u:d<1.5?1u:d<3.?2u:3u;
    float cap=80.-24.*smoothstep(.25,.5,d)-24.*smoothstep(.65,1.5,d)-20.*smoothstep(1.65,3.,d);
    float pairs=min(bud.w,80.);
    float kept=max(1.,floor(pairs*cap/80.+seed));
    float capacity=tier==0u?80.:tier==1u?56.:tier==2u?32.:12.;
    kept=min(kept,capacity);
    // Total projected side area before self-overlap is conserved even
    // when a ribbon represents several needles. No card alpha enters here.
    float meanWidth=up.w*info.x*info.x/(2.*kept*arc);
    // Bundling merges neighbouring silhouettes. Compensate only the
    // reduced grids, based on projected master triangles (not card alpha).
    meanWidth*=1.+.15*smoothstep(.45,3.,d);
    float3 axis=normalize(stem);
    float3 across=cross(mul(basis,up.xyz),axis);
    float3 right=across*rsqrt(max(1.e-20,dot(across,across)));
    Blade shot=(Blade)0;
    shot.p=float4(p,arc);
    shot.q=float4(stem,kept);
    shot.r=float4(right,meanWidth);
    shot.axis=float4(axis,seed);
    shot.meta=float4(cross(axis,right),capacity);
    // Keep the descriptor in the last row: fraction of old needles,
    // mean green pigment and relative length limits. Pack the view
    // state as small integers, all exactly representable in binary32.
    shot.state=data(first+3u);
    shot.meta.w+=256.*(info.y+256.*round(info.z*255.));
    uint ticket;
    InterlockedAdd(counts[576u+tier],1u,ticket);
    if(ticket<24576u) {
        uint slot=(384u+24u*tier)*1024u+ticket;
        blades[slot]=shot;
        InterlockedAdd(counts[slot>>10],1u);
    }
}
bool outside_view(Blade v) {
    // A quadratic blade is in its control hull. The radial offset is
    // bounded by half its width plus fold and ridge.
    float4 margin=max(max(clip_margin(v.p.xyz),clip_margin(v.q.xyz)),clip_margin(v.r.xyz));
    if(v.meta.y>=6.) margin=max(margin,clip_margin(v.axis.xyz));
    float radius=(.56+.5*abs(v.q.w))*v.p.w;
    float slack=(radius+.025)*(1.+max(right_width.w,up_height.w));
    return any(margin < -slack);
}
void append_blade(uint stand,uint bin,Blade v) {
    // One species in the editor may use all three banks. The material
    // array repeats the same material in that case.
    uint ticket;
    InterlockedAdd(counts[480u+stand*10u+bin],1u,ticket);
    uint start=boundary[bin],end=boundary[bin+1];
    uint capacity=(end-start)*1024u;
    if(field_rect.z<0.) {
        stand=ticket/capacity;
        ticket%=capacity;
    }
    if(stand>=3u || ticket>=capacity) return;
    uint offset=(128u*stand+start)*1024u+ticket;
    blades[offset]=v;
    InterlockedAdd(counts[offset>>10],1u);
}
// Keep the same page allocation as the near blades. Four leaves share
// one 96-byte record. Store half offsets, never half world coordinates.
uint pair16(float2 v) {
    uint2 bits=f32tof16(v);
    return bits.x|(bits.y<<16);
}
// Shared strips move toward their authored neighbour. The high 14 bits
// of the atlas word are the positive bfloat16 width, not a width boost.
float target_width(uint shape) {
    return asfloat((shape>>10u)<<16u);
}
// Fade a missing organ over a finite subinterval of the transition.
// Use the local identity and metre only, never the frame or append order.
float leaf_rank(uint organ,uint seed) {
    uint x=organ^seed;
    x=(x^(x>>16u))*0x7feb352du;
    x=(x^(x>>15u))*0x846ca68bu;
    return float(x>>16u)/65536.;
}
float retention(float weight,uint organ,uint seed) {
    float start=.64*leaf_rank(organ,seed);
    return smoothstep(start,start+.36,weight);
}
// Stage a matched organ's handoff within its own interval. At the
// midpoint one copy already covers the full width of the other. This
// avoids leaving a screen-door pattern where the two samplings differ
// (a mixed verge, a blade culled by the budget, or different wind).
float handoff(float weight,bool outgoing,uint organ,uint seed) {
    float at=.53+.32*leaf_rank(organ,seed);
    float t=outgoing ? 1.-weight:weight;
    return outgoing ? 1.-smoothstep(at,at+.15,t):smoothstep(at-.22,at,t);
}
uint azimuth(uint attr,bool mirror,uint turn) {
    uint angle=attr>>4u;
    if(mirror) angle=16u-angle;
    return (angle+32u-8u*turn)&31u;
}
void distant(uint kind,uint bin,uint first,uint count,uint groups,uint mask,uint shade,
             uint cogon,uint turf,uint keptCogon,uint pairs,
             float3 foot,float2 shift,float2 rot,uint turn,bool mirror,
             float scale,float tall,float2 breeze,uint thread,uint stride,
             float weight,bool outgoing,uint seed) {
    // Start at a different seed rank in each metre. Adjacent copies of
    // an oversubscribed stand should not all keep the very same roots.
    uint2 cell=asuint(int2(floor(foot.xz)));
    uint hash=cell.x*0x9e3779b9u+cell.y*0x85ebca6bu;
    hash=(hash^(hash>>16u))*0x7feb352du;
    // Rotate within the full species ranges. Changing the turf count
    // must not reshuffle either species as the viewer moves.
    hash^=hash>>15u;
    // Rotate whole culm/head pairs independently of the leaf ranges.
    // The stable fractional tie break avoids one identical plume per cell.
    uint heads=2u*pairs;
    uint leaves=cogon-heads;
    float share=float(pairs)*float(keptCogon)/float(max(1u,cogon));
    uint liveHeads=2u*min(keptCogon/2u,uint(share+float(hash&65535u)/65536.));
    uint headStart=2u*(hash%max(1u,pairs));
    uint cogonStart=hash%max(1u,leaves);
    uint turfStart=hash%max(1u,turf);
    // Reserve the second half of the six-bit range for the L3 ring
    // collapse after normal filtering saturates. Independent of the
    // overhead screen mask. Codes <= 60 keep the header finite.
    float d=length(foot-eye_focal.xyz)/max(.01,eye_focal.w);
    float collapse=bin==8u && outgoing ? (1.-weight)*smoothstep(16.,19.,d):0.;
    uint profile=uint(round(30.*(smoothstep(3.5,16.,d)+collapse)));
    uint wet=mask|(uint(reuse.y)<<9u)|(profile<<25u)
             |((shade&3u)<<23u)|((shade>>2u)<<31u);
    [unroll] for(uint s=0;s<2u;s++)
        wet|=uint(round(saturate(asfloat(contacts[2u+kind*2u+s]))*31.))<<(13u+5u*s);
    [loop] for(uint group=thread;group<groups;group+=stride) {
        uint4 packed[4];
        uint4 tails=0u;
        [unroll] for(uint k=0;k<4u;k++) {
            packed[k]=0u;
            uint index=group*4u+k;
            if(index>=count) continue;
            if(index<liveHeads) {
                index+=headStart;
                if(index>=heads) index-=heads;
            } else if(index<keptCogon) {
                index-=liveHeads;
                if(index>=leaves) continue;
                index+=cogonStart;
                if(index>=leaves) index-=leaves;
                index+=heads;
            } else {
                index=index-keptCogon+turfStart;
                if(index>=turf) index-=turf;
                index+=cogon;
            }
            float4 strip=data(first+index);
            uint id=uint(strip.x);
            float4 firstPoint=data(id);
            uint organ=uint(firstPoint.w)&3u;
            float span=strip.z;
            if(weight<1.) {
                uint shape=uint(strip.y);
                bool matched=outgoing ? (shape&480u)!=0u : (shape&512u)!=0u;
                // Keep the supporting stem and its plume on one clock.
                uint key=organ==1u ? id:uint(data(id+5u).w);
                if(matched && outgoing) {
                    span=lerp(span,target_width(shape),smoothstep(0.,.8,1.-weight));
                }
                span*=matched ? handoff(weight,outgoing,key,seed):retention(weight,key,seed);
                if(span*scale<.0005) continue;
            }
            float3 p=firstPoint.xyz;
            float3 q=data(id+1u).xyz;
            float3 r=data(id+2u).xyz;
            float3 root=data(id+4u).xyz;
            if(mirror) {
                p.z=2.*shift.y-p.z; q.z=2.*shift.y-q.z;
                r.z=2.*shift.y-r.z; root.z=2.*shift.y-root.z;
            }
            uint attr=uint(strip.w);
            uint tile=attr&15u;
            uint angle=azimuth(attr,mirror,turn);
            float2 anchor=rotate2((root.xz-shift)*scale,rot);
            float3 origin=float3(0.,height_at(foot.xz+anchor,foot.y)-foot.y,0.);
            float3 pivot=float3(anchor.x,origin.y+root.y*tall,anchor.y);
            uint species=uint(tile>=8u);
            float rangeM=length(foot.xz+anchor-eye_focal.xz);
            float4 force=0.;
            if(rangeM<24.) force=sample_contact(foot.xz+anchor,species)*(1.-smoothstep(18.,24.,rangeM));
            float load=asfloat(contacts[2u+kind*2u+species])*asfloat(contacts[9u+kind*4u+2u*species]);
            float2 slope=breeze*(1.-.75*force.w)+force.xy*1.36;
            float sag=min(.94,.84*force.w+.16*load);
            p=bend_organ(place(p,shift,rot,origin,scale,tall,0.),pivot,slope,sag);
            q=bend_organ(place(q,shift,rot,origin,scale,tall,0.),pivot,slope,sag);
            r=bend_organ(place(r,shift,rot,origin,scale,tall,0.),pivot,slope,sag);
            // A straight supporting culm needs no horizontal midpoint.
            // Reserve two maximum finite halfs (impossible local XZ) as
            // its tag without sacrificing blade precision or record space.
            uint middle=organ==0u ? 0x7bff7bffu : pair16(q.xz);
            packed[k]=uint4(pair16(p.xz),middle,pair16(r.xz),pair16(float2(p.y,q.y)));
            // Spend a bit on organ identity: old leaves and panicles
            // can use the same tile. Millimetre precision up to 32 mm,
            // then 2 mm up to 64 mm and a coarse tail to the pack limit.
            float mm=span*scale*1000.;
            float code=mm<=32. ? mm : (mm<=64. ? 16.+.5*mm : 48.+(mm-64.)*(15./190.));
            uint width=uint(clamp(round(code),1.,63.));
            uint leaf=uint(organ==1u);
            tails[k]=f32tof16(r.y)|(width<<16)|(leaf<<22)|(tile<<23)|(angle<<27);
        }
        if(!any(tails)) continue;
        Blade v;
        v.p=float4(foot,asfloat(wet));
        v.q=asfloat(packed[0]); v.r=asfloat(packed[1]);
        v.axis=asfloat(packed[2]); v.meta=asfloat(packed[3]); v.state=asfloat(tails);
        append_blade(kind,bin,v);
    }
}
#endif
// The same site drives both LOD selection and the metre representation.
// The high six bits in each of XYZ store the representative of four
// quarter-metre samples. This costs one load at either fine scale.
uint placement_sample(uint base,uint header,uint n,uint2 k) {
    if(n==1u) return header>>3u;
    uint2 q=n==4u ? k/2u:k;
    uint4 sites=uint4(site(base+1u+q.x+2u*q.y));
    if(n==4u) return sites[(k.x&1u)+2u*(k.y&1u)]&0x3ffffu;
    return (sites.x>>18u)|((sites.y>>18u)<<6u)|((sites.z>>18u)<<12u);
}
uint pixel_mask(uint lod,uint coverage) {
    return coverage==255u ? 0u : ((lod&1u)!=0u ? 511u-coverage:coverage);
}
float2 patch_wind(WindField flow_field, float3 anchor, float seconds) {
    float2 flow=wind_bend(flow_field,anchor);
    float phase=seconds*5.648+anchor.x*12.+anchor.z*9.+2.97;
    float ripple=sin(phase)*.12+sin(phase*1.61)*.026;
    return .69*(flow*(1.+ripple)+float2(-flow.y,flow.x)*ripple);
}

void layer(uint2 xz,uint base,float3 center,uint header,uint lod,uint coverage,uint total,bool outgoing,uint lane,uint workers,float2 breeze,float2 priorBreeze,bool forced) {
    if(lod>=5u || coverage==0u) return;
    uint n=lod==0u ? 4u : (lod<=2u ? 2u:1u);
    float weight=float(coverage)/float(total);
    float morph=outgoing ? 1.-weight:0.;
    // Only the 3D sheath/leaf assembly needs a common screen mask.
    // At other distances every organ owns its width. The independent
    // overhead attenuation must use the same samples on both sides.
    bool collar=lod==0u || (lod==1u && !outgoing);
    uint mask=collar ? pixel_mask(lod,coverage):pixel_mask(0u,total);
    uint seed=xz.x*0x9e3779b9u+xz.y*0x85ebca6bu;
    bool mirror=(header&4u)!=0u;
    uint turn=header&3u;
    float2 rot=float2(turn==0u ? 1.:(turn==2u ? -1.:0.),turn==1u ? 1.:(turn==3u ? -1.:0.));
    // The budget pass counts each occupied range once. The expansion
    // pass distributes neighbouring subcells first, then splits their
    // contiguous blade ranges across the remaining lanes.
#ifdef BUDGET
    const uint first=0u,step=1u;
#else
    uint parts=n*n;
    uint step=min(parts,workers/64u);
    uint first=(lane/64u)%step;
    uint thread=lane%64u+64u*((lane/64u)/step);
    uint stride=workers/step;
#endif
    [loop] for(uint j=first;j<n*n;j+=step) {
        uint2 k=uint2(j%n,j/n);
        uint packed=placement_sample(base,header,n,k);
        uint fill=(packed>>2)&255u;
        if(fill==0u) continue;
        uint kind=min(packed&3u,2u);
        float4 info=data(kind*4u);
        uint side=clamp(uint(info.x),1u,4u);
        uint dim=side*n;
        uint2 src=(xz*n+k)%dim;
        if(turn==1u) src=uint2(dim-1u-src.y,src.x);
        if(turn==2u) src=dim-1u-src;
        if(turn==3u) src=uint2(src.y,dim-1u-src.x);
        if(mirror) src.y=dim-1u-src.y;
        uint offset=lod==0u ? 0u : (lod==1u ? 16u:(lod==2u ? 20u:21u+lod));
        float4 part=data(uint(info.z)+side*side*offset+src.y*dim+src.x);
        float scale=.42+.58*float(fill)/255.;
        float tall=float((packed>>10)&255u)/150.;
        float3 foot=center+float3((float2(k)+.5)/float(n)-.5,0.).xzy;
        // A change of sample pitch must not translate the roots in a
        // single step. Collapse the offset from the parent centre using
        // its fill scale, in world space after the rotation/reflection.
        // Treat unlike habitats as separate populations.
        if(morph>0. && (lod==0u || lod==2u)) {
            uint parent=placement_sample(base,header,n/2u,k/2u);
            if((parent&3u)==kind) {
                float parentScale=.42+.58*float((parent>>2u)&255u)/255.;
                float2 mid=center.xz+(float2(k/2u)+.5)/float(n/2u)-.5;
                foot.xz=lerp(foot.xz,mid+(foot.xz-mid)*parentScale,morph);
                scale=lerp(scale,parentScale,morph);
                tall=lerp(tall,float((parent>>10u)&255u)/150.,morph);
            }
        }
        float2 shear=breeze*info.y;
        uint ranges=min(8u,uint(part.y)&15u);
        [loop] for(uint batch=0;batch<ranges;++batch) {
            float4 range=data(uint(part.x)+batch);
            uint bin=min(9u,uint(range.z)&15u);
            uint organs=min(uint(range.y),875000u);
            uint cogon=min(organs,uint(range.w));
            uint turf=organs-cogon;
            // Let the ground take over the short canopy at roughly 6 to 4
            // pixels. Include L2 because overhead views extend its range.
            // Forced editor plots always show the complete authored LOD.
            if(lod>=2u && !forced && turf>0u) {
                float d=length(foot-eye_focal.xyz)/max(.01,eye_focal.w);
                float fade=smoothstep(11.,20.,d/clamp(tall,.72,1.24));
                organs=cogon+uint(round(float(turf)*(1.-fade)));
            }
            uint count=lod>=3u ? (organs+3u)/4u : organs;
            // A forced full-detail 4 m plot can exceed a bank. Allocate
            // the immediate metre first so distant leaves never erase a
            // filament in a 30 cm close-up. Thin both rings proportionally.
            bool nearRoot=lod==0u && length(foot.xz-eye_focal.xz)<1.;
            uint demandIndex=510u+kind*10u+bin;
            uint patchIndex=570u+kind*2u+(lod==4u ? 1u:0u);
#ifdef BUDGET
            InterlockedAdd(counts[demandIndex+(nearRoot ? 0u:30u)],count);
            if(lod>=3u && count>0u) InterlockedAdd(counts[patchIndex],1u);
#else
            uint patches=lod>=3u ? counts[patchIndex]:0u;
            count=granted(bin,demandIndex,count,nearRoot,patches);
            uint live=min(organs,lod>=3u ? count*4u:count);
            uint keptCogon=min(cogon,uint(ceil(float(live)*(float(cogon)/float(max(organs,1u))))));
            if(lod>=3u) {
                uint shade=uint(round(float(uint(part.y)>>4)*scale));
                distant(kind,bin,uint(range.x),organs,count,mask,shade,cogon,turf,keptCogon,min(cogon/2u,uint(range.z)>>4u),
                        foot,part.zw,rot,turn,
                        mirror,scale,tall,shear,thread,stride,weight,outgoing,seed);
                continue;
            }
            uint canopy=lod==2u ? canopy_weight(foot):0u;
            [loop] for(uint i=thread;i<count;i+=stride) {
                uint index=i<keptCogon ? i:i+(cogon-keptCogon);
                float4 strip=data(uint(range.x)+index);
                uint a=uint(strip.x);
                Blade v;
                v.p=data(a); v.q=data(a+1); v.r=data(a+2); v.axis=data(a+3);
                uint tag=uint(v.p.w);
                v.p.w=float(tag&3u);
                float4 root=data(a+4);
                float4 more=data(a+5);
                uint shape=uint(strip.y);
                uint next=(shape>>5u)&15u;
                uint bladeMask=mask;
                float span=strip.z;
                float collapse=0.;
                if(weight<1.) {
                    uint key=v.p.w==1. ? a:uint(more.w);
                    if(outgoing ? next!=0u : (shape&512u)!=0u) {
                        if(outgoing) {
                            collapse=smoothstep(0.,.80,morph);
                            span=lerp(span,target_width(shape),collapse);
                        }
                        if(!collar) {
                            span*=handoff(weight,outgoing,key,seed);
                            if(span==0.) continue;
                        }
                    } else if(lod!=0u || (strip.w==0. && v.p.w!=2.)) {
                        // Keep the sheath and its attachment in the same
                        // screen mask for the entire first transition.
                        float keep=retention(weight,key,seed);
                        if(keep==0.) continue;
                        span*=keep;
                        bladeMask=pixel_mask(0u,total);
                    }
                }
                bool attached=lod==0u && strip.w>0.;
                float4 link=0.;
                float diameter=0.;
                if(attached) {
                    float4 parent=data(uint(strip.w));
                    link=data(uint(strip.w)+1u);
                    uint family=4u+uint(v.axis.w>=8.);
                    if(uint(link.z)>=granted(family,510u+kind*10u+family,uint(link.w),nearRoot,0u)) continue;
                    // Carry the parent tip through the very same placement and
                    // node deformation as the tube. Keep the blade controls.
                    v.p.xyz=parent.xyz;
                    diameter=parent.w*scale;
                }
                if(mirror) {
                    v.p.z=2.*part.w-v.p.z;
                    v.q.z=2.*part.w-v.q.z;
                    v.r.z=2.*part.w-v.r.z;
                    root.z=2.*part.w-root.z;
                    // Preserve the up vector of a reflected folded blade.
                    v.axis.xy=-v.axis.xy; v.r.w=-v.r.w;
                }
                float3 origin=foot;
                float2 localRoot=root.xz-part.zw;
                float2 anchor=foot.xz+rotate2(localRoot*scale,rot);
                origin.y=height_at(anchor,foot.y);
                // One response per rooted plant, including all plume
                // filaments. Blend back to the patch wind on the next LOD.
                uint species=uint(v.axis.w>=8.);
                uint param=8u+kind*4u+2u*species;
                float flex=saturate(asfloat(contacts[param]));
                float wet=saturate(asfloat(contacts[2u+kind*2u+species]));
                float load=wet*saturate(asfloat(contacts[param+1u]));
                float rangeM=length(anchor-eye_focal.xz);
                float4 force=0.;
                if(rangeM<24.) {
                    force=sample_contact(anchor,species)*(1.-smoothstep(18.,24.,rangeM));
                }
                float2 push=force.xy;
                float drop=force.w;
                float ribbon=lod==2u && v.p.w==1. ? collapse:0.;
                float2 localShear=shear;
                float2 priorShear=priorBreeze*info.y;
                // A runner connects two ground nodes at equal height in the
                // source plot. Upright sheaths share its stem tag, but must
                // bend with the leaves attached along their centre line.
                bool runner=v.p.w==2. && v.p.y==v.r.y;
                {
                    float reach=saturate((8.-rangeM)*.2);
                    float2 sway=sin(front_time.w*6.1+dot(foot.xz,float2(3.,2.)) + frac(more.w*.0001)*6.28);
                    sway.y=sin(reuse.z*6.1+dot(foot.xz,float2(3.,2.)) + frac(more.w*.0001)*6.28);
                    float response=(1.-.84*more.z)*(.78+.32*frac(more.w/16777216.));
                    localShear=lerp(shear,breeze*response*(.78+.42*flex+.14*sway.x),reach);
                    priorShear=lerp(priorShear,priorBreeze*response*(.78+.42*flex+.14*sway.y),reach);
                }
                // A common pivot and contact keep culms and attached leaves
                // coherent. Do not carry motion through a discontinuity.
                float2 delta=(priorShear-localShear)*(1.-.75*drop);
                localShear*=1.-.75*drop;
                float2 windSlope=localShear;
                localShear=0.;
                float3 end=place(v.r.xyz,part.zw,rot,origin,scale,tall,localShear);
                v.p.xyz=place(v.p.xyz,part.zw,rot,origin,scale,tall,localShear);
                v.q.xyz=place(v.q.xyz,part.zw,rot,origin,scale,tall,localShear);
                v.r.xyz=end;
                float3 tip=0.,node=0.;
                if(runner) {
                    v.r.y=height_at(end.xz,origin.y)+root.y*tall;
                    v.q.y=(v.r.y+v.p.y)*.5;
                } else {
                    // Bend about the actual node, including its offset above
                    // the soil. Collinear attachment points stay collinear.
                    float3 pivot=float3(anchor.x,origin.y+root.y*tall,anchor.y);
                    float2 slope=windSlope+push*1.36;
                    float sag=min(.94,.84*drop+.16*load);
                    v.p.xyz=bend_organ(v.p.xyz,pivot,slope,sag);
                    v.q.xyz=bend_organ(v.q.xyz,pivot,slope,sag);
                    v.r.xyz=bend_organ(v.r.xyz,pivot,slope,sag);
                    if(attached) {
                        tip=v.p.xyz;
                        node=pivot;
                        v.p.xyz=sheath_ring(node,tip,diameter,link.x,species==0u ? 5.:11.).center;
                    }
                    if(v.p.w==1.) {
                        float fall=(1.-ribbon)*load*.12*length(v.r.xyz-v.p.xyz);
                        v.r.y=max(origin.y+.0008,v.r.y-fall);
                        v.q.y=max(origin.y+.0008,v.q.y-.25*fall);
                    }
                }
                // The authored stand is thinned by its placement scale.
                // Keep the sky samples independent of camera culling and
                // the LOD dither. Bit 29 tags a live blade (exponent 64..127).
                uint2 shade=uint2(round(float2((tag>>2u)&7u,tag>>5u)*scale));
                uint leafFlags=bladeMask|(uint(round(wet*255.))<<9)|(canopy<<17u)
                              |(shade.x<<23u)|(shade.y<<26u)|(1u<<29u);
                {
                    float type=v.p.w;
                    v.axis.xz=rotate2(v.axis.xz,rot);
                    // Match the quantized transverse direction of the
                    // packed 3-segment ribbon, including its clean edges.
                    if(ribbon>0.) {
                        float sn,cs;
                        sincos(float(azimuth(uint(strip.w),mirror,turn))*.19634954,sn,cs);
                        v.axis.xyz=lerp(v.axis.xyz,float3(cs,0.,sn),ribbon);
                        v.q.w*=1.-ribbon;
                        v.r.w*=1.-ribbon;
                        root.w=lerp(root.w,1.,ribbon);
                        more.x*=1.-ribbon;
                    }
                    v.p.w=span*scale;
                    uint rings=(shape&31u)|(next<<5u)|(uint(round(255.*collapse))<<9u);
                    v.meta=float4(float(rings),type,root.w,more.x);
                    v.state=float4(more.y,ribbon,0.,asfloat(leafFlags));
                    if(attached) {
                        // One integer-valued float encodes the insertion ring
                        // and its azimuth. The horizontal side carries diameter.
                        uint sector=(uint(mirror ? 12.-2.*link.y : 2.*link.y)+12u-3u*turn)%12u;
                        v.meta.y=6.+12.*(link.x-1.)+float(sector);
                        v.state.yz=v.axis.xz*diameter;
                        v.axis.xyz=tip;
                        v.p.xyz=node;
                    } else if(type==2. && !runner) {
                        v.meta.y=5.;
                        v.meta.w=float(12u-3u*turn);
                    }
                }
                if(!outside_view(v)) {
                    if(!runner && reuse.x!=0. && rangeM<19.) {
                        // Two signed bytes above the 8-bit organ. FP32 holds
                        // the full 24-bit integer without a larger instance.
                        uint2 velocity=uint2(int2(round(clamp(delta*3072.,-127.,127.))))&255u;
                        v.meta.y+=float((velocity.x<<8u)|(velocity.y<<16u));
                    }
                    append_blade(kind,bin,v);
                }
            }
#endif
        }
    }
}
[numthreads(64,1,1)]
#ifdef BUDGET
void main(uint group:SV_DispatchThreadID) {
    const uint lane=0u,workers=1u;
#else
void main(uint group:SV_GroupID,uint threadId:SV_GroupIndex) {
#endif
    int2 eye=int2(floor(eye_focal.xz-field_rect.xy));
    // Camera-centred resident window, subdivided into 4096 independent strips.
    // Studio uses a signed focus-tile size (negative isolates), zero
    // denotes a single plot. The game supplies the conservative LOD range.
    bool studio=abs(controls.y)<=4.;
    uint radius=studio ? 160u : clamp(uint(controls.y),1u,255u);
    uint size=2u*radius+1u;
    // A 511 m maximum window maps injectively into this 512 x 512 ring.
    // The budget kernel owns one cell per thread. Cull only consumes its
    // decisions, so the allocation and vertex passes agree even on cuts.
#ifdef BUDGET
    [loop] for(uint id=group;id<size*size;id+=262144u) {
#else
    // 4096 groups stripe the outer window. The next 13*13*32
    // groups cover a disjoint square around the camera. One dense
    // near cell can contain thousands of blades and dominate a wave.
    emit_shoot(group*64u+threadId);
    bool inner=group>=4096u;
    uint job=group-4096u;
    uint lane=threadId+(inner ? 64u*(job%32u):0u);
    uint workers=inner ? 2048u:64u;
    uint edge=inner ? 13u:size;
    uint start=inner ? job/32u:group;
    [loop] for(uint id=start;id<edge*edge;id+=4096u) {
#endif
#ifdef BUDGET
        int2 cell=eye+int2(id%size,id/size)-int(radius);
#else
        int2 deltaCell=int2(id%edge,id/edge)-int(edge/2u);
        if(inner ? any(abs(deltaCell)>int(radius)) : all(abs(deltaCell)<=6)) continue;
        int2 cell=eye+deltaCell;
#endif
        if(any(cell<0)||any(cell>=int2(abs(field_rect.zw)))) continue;
        uint slot=(uint(cell.x)&511u)+512u*(uint(cell.y)&511u);
        uint previous=decisions[slot];
#ifdef BUDGET
        decisions[slot]=0u;
#else
        if(previous==0u) continue;
#endif
        uint base=uint(site(1).y)+5u*(uint(cell.y)*uint(abs(field_rect.z))+uint(cell.x));
        float4 head=site(base);
#ifdef BUDGET
        if(head.w<0.) continue;
        float3 delta=head.xyz-eye_focal.xyz;
        float z=dot(delta,front_time.xyz);
        // One metre can contain subcells from different stands. Cull
        // against their shared envelope so a high panicle stays in view
        // even when the base of its plant has left the screen.
        float reach=data(0).w;
        if(z< -reach || abs(dot(delta,right_width.xyz))>z*right_width.w+reach || abs(dot(delta,up_height.xyz))>z*up_height.w+reach) continue;
        float dist=length(delta);
        uint kind=min((uint(head.w)>>3)&3u,2u);
        bool focus=studio ? (controls.y==0. || all(floor(head.xz/max(1.,abs(controls.y)))==controls.zw)) : dist<2.;
        if(controls.y<0. && !focus) continue;
        bool forced=controls.x>=0. && focus;
        float4 ends=data(4u*kind+1);
        float4 fades=data(4u*kind+2);
        float2 last=data(4u*kind+3).xy;
        float overhead=saturate((-front_time.y-.5)*6.5);
        float d=dist/max(.01,eye_focal.w);
        // Lower edges merge into the ground before the tall core.
        // Never expand the dispatch radius or shorten close-up detail.
        float growth=float((uint(head.w)>>13u)&255u)/150.;
        d*=1.+smoothstep(ends.z,ends.w,d)*.22*saturate((1.-growth)*2.);
        if(!forced && d>last.x*(1.+last.y)) continue;
        // Retain blade silhouettes under the camera. Attenuate distant leaves
        // past the extended blade range without revealing a bare chart.
        ends.z=min(ends.z*(1.+overhead*1.15),ends.w-.1);
        float cov=1.-.52*overhead*saturate((d/ends.z-.88)*2.5);
        uint level=5u;
        float ratio=0.;
        [unroll] for(uint l=0;l<5;++l) {
            float2 e=l==4 ? last:float2(ends[min(l,3u)],fades[min(l,3u)]);
            ratio=saturate(.5+(e.x/max(.01,d)-1.)/max(.01,e.y));
            if(ratio>0.) {level=l;break;}
        }
        if(forced) {level=min(uint(controls.x),5u);ratio=1.;cov=1.;}
        if(level>=5u) continue;
        // Deadband on the continuous cross-fade. Ignore history on cuts,
        // material replacement, diagnostic forcing and disjoint window moves.
        if(!forced && reuse.x!=0. && (previous&7u)==level) {
            float prior=float((previous>>3)&255u)/max(1.,float((previous>>11)&255u));
            if(abs(ratio-prior)<.005 && ratio>0. && ratio<1.) ratio=prior;
        }
        uint total=uint(round(cov*255.));
        uint fine=uint(round(ratio*total));
        if(total==0u) continue;
        decisions[slot]=level|(fine<<3)|(total<<11)|(uint(forced)<<19);
        float2 bend=0.,oldBend=0.;
#else
        uint level=previous&7u;
        uint fine=(previous>>3)&255u;
        uint total=(previous>>11)&255u;
        bool forced=(previous&(1u<<19))!=0u;
        float2 bend=patch_wind(wind,head.xyz,front_time.w);
        float2 oldBend=level<3u && reuse.x!=0. ? patch_wind(last_wind,head.xyz,reuse.z):bend;
#endif
        layer(uint2(cell),base,head.xyz,uint(head.w),level,fine,total,true,lane,workers,bend,oldBend,forced);
        layer(uint2(cell),base,head.xyz,uint(head.w),level+1u,total-fine,total,false,lane,workers,bend,oldBend,forced);
    }
}
#endif
