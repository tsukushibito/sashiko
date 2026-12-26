struct Panel {
    center: vec4<f32>,
    u: vec4<f32>,
    v: vec4<f32>,
    radiance: vec4<f32>,
}

struct Frame {
    frame: vec4<u32>,
    originBias: vec4<f32>,
    stepLimit: vec4<f32>,
    counts: vec4<u32>,
    sky: vec4<f32>,
    panels: array<Panel, 8>,
    sunDirection: vec4<f32>,
    sunLuxCount: vec4<f32>,
    farOriginBias: vec4<f32>,
    farStepLimit: vec4<f32>,
    nearRing: vec4<u32>,
    farRing: vec4<u32>,
    plan: array<u32>,
}

struct History {
    atlas: array<vec4<f32>>,
}

struct World {
    scene: array<vec4<f32>>,
}

struct RegionalProbe {
    mass: array<vec4<f32>, 16>,
    ordinal: array<vec4<f32>, 16>,
    history: array<vec4<f32>, 216>,
    signal: vec4<f32>,
    schedule: vec4<f32>,
}

struct RegionalState {
    detector: array<vec4<f32>, 2>,
    clockState: array<vec4<u32>, 2>,
    probes: array<RegionalProbe>,
}

struct Ray {
    directionDistance: vec4<f32>,
    indirect: vec4<f32>,
}

struct Result {
    rays: array<Ray>,
}

var<private> sdfUnknown: bool;
@group(0) @binding(1)
var<storage> unnamed: Frame;
@group(0) @binding(2)
var<storage> unnamed_1: History;
@group(0) @binding(0)
var<storage> unnamed_2: World;
var<private> sdfNormal: mat3x3<f32>;
@group(0) @binding(4)
var<storage> unnamed_3: RegionalState;
var<private> gl_LocalInvocationID_1: vec3<u32>;
var<workgroup> guideMass: array<f32, 64>;
var<workgroup> cdf: array<f32, 64>;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<workgroup> chosen: array<u32, 48>;
@group(0) @binding(3)
var<storage, read_write> unnamed_4: Result;
var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> retrace: atomic<u32>;
var<workgroup> fixedKey: array<f32, 32>;
var<workgroup> ddgiDecision: u32;

fn lightingCount_u0028_u1_u003b(p: ptr<function, u32>) -> u32 {
    let _e148 = (*p);
    let _e153 = unnamed_3.probes[_e148].schedule[0u];
    return select(56u, 112u, (abs(_e153) == 112f));
}

fn hash_u0028_u1_u003b(v: ptr<function, u32>) -> u32 {
    let _e148 = (*v);
    let _e151 = (*v);
    (*v) = (_e151 ^ (_e148 >> bitcast<u32>(16i)));
    let _e153 = (*v);
    (*v) = (_e153 * 2146121005u);
    let _e155 = (*v);
    let _e158 = (*v);
    (*v) = (_e158 ^ (_e155 >> bitcast<u32>(15i)));
    let _e160 = (*v);
    (*v) = (_e160 * 2221713035u);
    let _e162 = (*v);
    let _e163 = (*v);
    return (_e162 ^ (_e163 >> bitcast<u32>(16i)));
}

fn rand_u0028_u1_u003b(v_1: ptr<function, u32>) -> f32 {
    var param: u32;

    let _e149 = (*v_1);
    param = _e149;
    let _e150 = hash_u0028_u1_u003b((&param));
    return (f32((_e150 >> bitcast<u32>(8i))) * 0.000000059604645f);
}

fn prepareSequence_u0028_u1_u003b(probe: ptr<function, u32>) {
    var j: u32;
    var lane: u32;
    var q: u32;
    var param_1: u32;
    var seed: u32;
    var param_2: u32;
    var param_3: u32;
    var param_4: u32;
    var param_5: u32;
    var choice: f32;
    var param_6: u32;
    var bin: u32;
    var hi: u32;
    var mid: u32;

    let _e163 = gl_LocalInvocationID_1[0u];
    j = _e163;
    let _e165 = gl_WorkGroupID_1[0u];
    lane = _e165;
    let _e166 = (*probe);
    param_1 = _e166;
    let _e167 = lightingCount_u0028_u1_u003b((&param_1));
    q = _e167;
    let _e168 = j;
    let _e169 = q;
    if (_e168 < (24u * (_e169 / 56u))) {
        let _e173 = (*probe);
        param_2 = _e173;
        let _e174 = hash_u0028_u1_u003b((&param_2));
        let _e177 = unnamed.frame[0u];
        param_3 = _e177;
        let _e178 = hash_u0028_u1_u003b((&param_3));
        let _e182 = unnamed.frame[2u];
        param_4 = (_e182 + 127u);
        let _e184 = hash_u0028_u1_u003b((&param_4));
        let _e186 = j;
        param_5 = (((_e174 ^ _e178) ^ _e184) ^ ((_e186 / 24u) * 277803737u));
        let _e190 = hash_u0028_u1_u003b((&param_5));
        seed = _e190;
        let _e191 = j;
        let _e194 = seed;
        param_6 = _e194;
        let _e195 = rand_u0028_u1_u003b((&param_6));
        let _e199 = cdf[63i];
        choice = (((f32((_e191 % 24u)) + _e195) / 24f) * _e199);
        bin = 0u;
        hi = 63u;
        loop {
            let _e201 = bin;
            let _e202 = hi;
            if (_e201 < _e202) {
                let _e204 = bin;
                let _e205 = hi;
                mid = ((_e204 + _e205) / 2u);
                let _e208 = mid;
                let _e210 = cdf[_e208];
                let _e211 = choice;
                if (_e210 <= _e211) {
                    let _e213 = mid;
                    bin = (_e213 + 1u);
                } else {
                    let _e215 = mid;
                    hi = _e215;
                }
                continue;
            } else {
                break;
            }
        }
        let _e216 = j;
        let _e218 = cdf[63i];
        let _e220 = bin;
        chosen[_e216] = select(64u, _e220, (_e218 > 0f));
    }
    workgroupBarrier();
    let _e223 = j;
    if (_e223 < 6u) {
        let _e225 = lane;
        let _e228 = j;
        let _e230 = j;
        let _e233 = chosen[(_e230 * 4u)];
        let _e235 = j;
        let _e239 = chosen[((_e235 * 4u) + 1u)];
        let _e241 = j;
        let _e245 = chosen[((_e241 * 4u) + 2u)];
        let _e247 = j;
        let _e251 = chosen[((_e247 * 4u) + 3u)];
        let _e254 = Ray(vec4<f32>(0f, 0f, 0f, 0f), vec4<f32>(f32(_e233), f32(_e239), f32(_e245), f32(_e251)));
        unnamed_4.rays[(((_e225 * 160u) + 144u) + _e228)].directionDistance = _e254.directionDistance;
        unnamed_4.rays[(((_e225 * 160u) + 144u) + _e228)].indirect = _e254.indirect;
    }
    workgroupBarrier();
    return;
}

fn prepareGuide_u0028_u1_u003b(probe_1: ptr<function, u32>) {
    var bin_1: u32;
    var sum: f32;
    var j_1: u32;

    let _e152 = gl_LocalInvocationID_1[0u];
    bin_1 = _e152;
    let _e153 = bin_1;
    if (_e153 < 64u) {
        let _e155 = bin_1;
        let _e156 = (*probe_1);
        let _e157 = bin_1;
        let _e159 = bin_1;
        let _e166 = unnamed_3.probes[_e156].mass[(_e157 / 4u)][(_e159 % 4u)];
        guideMass[_e155] = _e166;
    }
    workgroupBarrier();
    let _e168 = bin_1;
    if (_e168 == 0u) {
        sum = 0f;
        j_1 = 0u;
        loop {
            let _e170 = j_1;
            if (_e170 < 64u) {
                let _e172 = j_1;
                let _e174 = guideMass[_e172];
                let _e175 = sum;
                sum = (_e175 + _e174);
                let _e177 = j_1;
                let _e178 = sum;
                cdf[_e177] = _e178;
                continue;
            } else {
                break;
            }
            continuing {
                let _e180 = j_1;
                j_1 = (_e180 + bitcast<u32>(1i));
            }
        }
    }
    workgroupBarrier();
    return;
}

fn hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(material: ptr<function, vec4<f32>>, roughnessTag: ptr<function, f32>, n: ptr<function, vec3<f32>>, v_2: ptr<function, vec3<f32>>, l: ptr<function, vec3<f32>>) -> vec3<f32> {
    var roughness: f32;
    var metal: f32;
    var nl: f32;
    var nv: f32;
    var halfVector: vec3<f32>;
    var h: vec3<f32>;
    var nh: f32;
    var vh: f32;
    var f0_: vec3<f32>;
    var fresnel: vec3<f32>;
    var alpha: f32;
    var a2_: f32;
    var denom: f32;
    var visibility: f32;

    let _e166 = (*roughnessTag);
    if (_e166 < 1f) {
        let _e168 = (*material);
        return _e168.xyz;
    }
    let _e170 = (*roughnessTag);
    roughness = clamp((_e170 - 1f), 0f, 1f);
    let _e174 = (*material)[3u];
    metal = clamp(_e174, 0f, 1f);
    let _e176 = (*n);
    let _e177 = (*l);
    nl = max(dot(_e176, _e177), 0f);
    let _e180 = (*n);
    let _e181 = (*v_2);
    nv = max(dot(_e180, _e181), 0f);
    let _e184 = (*v_2);
    let _e185 = (*l);
    halfVector = (_e184 + _e185);
    let _e187 = halfVector;
    let _e188 = halfVector;
    let _e189 = halfVector;
    h = (_e187 * inverseSqrt(max(dot(_e188, _e189), 0.000000000001f)));
    let _e194 = (*n);
    let _e195 = h;
    nh = clamp(dot(_e194, _e195), 0f, 1f);
    let _e198 = (*v_2);
    let _e199 = h;
    vh = clamp(dot(_e198, _e199), 0f, 1f);
    let _e202 = (*material);
    let _e204 = metal;
    f0_ = mix(vec3<f32>(0.04f, 0.04f, 0.04f), _e202.xyz, vec3(_e204));
    let _e207 = f0_;
    let _e208 = f0_;
    let _e211 = vh;
    fresnel = (_e207 + ((vec3(1f) - _e208) * pow((1f - _e211), 5f)));
    let _e216 = roughness;
    let _e217 = roughness;
    alpha = max((_e216 * _e217), 0.41421357f);
    let _e220 = alpha;
    let _e221 = alpha;
    a2_ = (_e220 * _e221);
    let _e223 = a2_;
    let _e225 = nh;
    let _e227 = nh;
    denom = (1f + (((_e223 - 1f) * _e225) * _e227));
    let _e230 = nv;
    let _e231 = a2_;
    let _e232 = a2_;
    let _e234 = nl;
    let _e236 = nl;
    let _e241 = nl;
    let _e242 = a2_;
    let _e243 = a2_;
    let _e245 = nv;
    let _e247 = nv;
    visibility = (0.5f / max(((_e230 * sqrt((_e231 + (((1f - _e232) * _e234) * _e236)))) + (_e241 * sqrt((_e242 + (((1f - _e243) * _e245) * _e247))))), 0.000001f));
    let _e255 = fresnel;
    let _e258 = metal;
    let _e261 = (*material);
    let _e264 = fresnel;
    let _e265 = a2_;
    let _e266 = denom;
    let _e267 = denom;
    let _e271 = visibility;
    return ((((vec3(1f) - _e255) * (1f - _e258)) * _e261.xyz) + ((_e264 * (_e265 / (_e266 * _e267))) * _e271));
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v_3: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e152 = (*turn)[0u];
    if _e152 {
        let _e153 = (*v_3);
        local = _e153.yzx;
    } else {
        let _e156 = (*turn)[1u];
        if _e156 {
            let _e157 = (*v_3);
            local_1 = _e157.zxy;
        } else {
            let _e159 = (*v_3);
            local_1 = _e159;
        }
        let _e160 = local_1;
        local = _e160;
    }
    let _e161 = local;
    return _e161;
}

fn sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(p_1: ptr<function, vec3<f32>>, turn_1: ptr<function, vec2<bool>>, s: ptr<function, vec2<f32>>, dz: ptr<function, f32>, a: ptr<function, vec3<f32>>, b: ptr<function, vec3<f32>>, c: ptr<function, vec3<f32>>) -> f32 {
    var param_7: vec3<f32>;
    var param_8: vec2<bool>;
    var param_9: vec3<f32>;
    var param_10: vec2<bool>;
    var param_11: vec3<f32>;
    var param_12: vec2<bool>;
    var u: vec2<f32>;
    var v_4: vec2<f32>;
    var w: vec2<f32>;
    var bary: vec3<f32>;
    var det: f32;
    var phi_1318_: bool;
    var phi_1319_: bool;

    let _e165 = (*a);
    let _e166 = (*p_1);
    param_7 = (_e165 - _e166);
    let _e168 = (*turn_1);
    param_8 = _e168;
    let _e169 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_7), (&param_8));
    (*a) = _e169;
    let _e170 = (*b);
    let _e171 = (*p_1);
    param_9 = (_e170 - _e171);
    let _e173 = (*turn_1);
    param_10 = _e173;
    let _e174 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_9), (&param_10));
    (*b) = _e174;
    let _e175 = (*c);
    let _e176 = (*p_1);
    param_11 = (_e175 - _e176);
    let _e178 = (*turn_1);
    param_12 = _e178;
    let _e179 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_11), (&param_12));
    (*c) = _e179;
    let _e180 = (*a);
    let _e182 = (*s);
    let _e184 = (*a)[2u];
    u = (_e180.xy - (_e182 * _e184));
    let _e187 = (*b);
    let _e189 = (*s);
    let _e191 = (*b)[2u];
    v_4 = (_e187.xy - (_e189 * _e191));
    let _e194 = (*c);
    let _e196 = (*s);
    let _e198 = (*c)[2u];
    w = (_e194.xy - (_e196 * _e198));
    let _e202 = v_4[0u];
    let _e204 = w[1u];
    let _e207 = v_4[1u];
    let _e209 = w[0u];
    let _e213 = w[0u];
    let _e215 = u[1u];
    let _e218 = w[1u];
    let _e220 = u[0u];
    let _e224 = u[0u];
    let _e226 = v_4[1u];
    let _e229 = u[1u];
    let _e231 = v_4[0u];
    bary = vec3<f32>(((_e202 * _e204) - (_e207 * _e209)), ((_e213 * _e215) - (_e218 * _e220)), ((_e224 * _e226) - (_e229 * _e231)));
    let _e236 = bary[0u];
    let _e238 = bary[1u];
    let _e241 = bary[2u];
    det = ((_e236 + _e238) + _e241);
    let _e243 = det;
    let _e244 = (_e243 == 0f);
    phi_1319_ = _e244;
    if !(_e244) {
        let _e246 = bary;
        let _e248 = any((_e246 < vec3<f32>(0f, 0f, 0f)));
        phi_1318_ = _e248;
        if _e248 {
            let _e249 = bary;
            phi_1318_ = any((_e249 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e253 = phi_1318_;
        phi_1319_ = _e253;
    }
    let _e255 = phi_1319_;
    if _e255 {
        return -1f;
    }
    let _e256 = bary;
    let _e258 = (*a)[2u];
    let _e260 = (*b)[2u];
    let _e262 = (*c)[2u];
    let _e265 = det;
    let _e266 = (*dz);
    return (dot(_e256, vec3<f32>(_e258, _e260, _e262)) / (_e265 * _e266));
}

fn infiniteBits_u0028_vf3_u003b(v_5: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e148 = (*v_5);
    return ((bitcast<vec3<u32>>(_e148) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_6: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e148 = (*v_6);
    return ((bitcast<vec3<u32>>(_e148) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn sdfIncomplete_u0028_() {
    sdfUnknown = true;
    return;
}

fn sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b(origin: ptr<function, vec3<f32>>, direction: ptr<function, vec3<f32>>, limit: ptr<function, f32>, epsilon: ptr<function, f32>, anyHit: ptr<function, bool>, best: ptr<function, f32>) -> i32 {
    var found: i32;
    var size: u32;
    var footer: vec4<u32>;
    var table: u32;
    var instance: u32;
    var row: u32;
    var h_1: vec4<u32>;
    var r0_: vec4<f32>;
    var r1_: vec4<f32>;
    var r2_: vec4<f32>;
    var axes: mat3x3<f32>;
    var p_2: vec3<f32>;
    var d: vec3<f32>;
    var grid: vec4<f32>;
    var dims: vec4<u32>;
    var width: f32;
    var start: vec3<f32>;
    var param_13: vec3<f32>;
    var param_14: vec3<f32>;
    var param_15: vec3<f32>;
    var param_16: vec3<f32>;
    var inv: vec3<f32>;
    var nearT: vec3<f32>;
    var farT: vec3<f32>;
    var first: vec3<f32>;
    var last: vec3<f32>;
    var t: f32;
    var stop: f32;
    var ad: vec3<f32>;
    var turn_2: vec2<bool>;
    var aligned: vec3<f32>;
    var param_17: vec3<f32>;
    var param_18: vec2<bool>;
    var shear: vec2<f32>;
    var norm2_: f32;
    var budget: u32;
    var q_1: vec3<f32>;
    var param_19: vec3<f32>;
    var lookup: vec3<f32>;
    var cell: vec3<u32>;
    var index: u32;
    var slot: u32;
    var pair: vec4<f32>;
    var info: vec2<f32>;
    var local_2: vec2<f32>;
    var f: vec3<f32>;
    var off: vec3<f32>;
    var radius: f32;
    var along: f32;
    var inside: f32;
    var safe: f32;
    var local_3: f32;
    var tagged: u32;
    var begin: u32;
    var end: u32;
    var local_4: f32;
    var boundary: vec3<f32>;
    var child: vec3<u32>;
    var j_2: u32;
    var range: u32;
    var lo: u32;
    var hi_1: u32;
    var paths: vec3<f32>;
    var exitT: f32;
    var j_3: u32;
    var id: u32;
    var a_1: u32;
    var distance_: f32;
    var param_20: vec3<f32>;
    var param_21: vec2<bool>;
    var param_22: vec2<f32>;
    var param_23: f32;
    var param_24: vec3<f32>;
    var param_25: vec3<f32>;
    var param_26: vec3<f32>;
    var phi_1371_: bool;
    var phi_1380_: bool;
    var phi_1389_: bool;
    var phi_1397_: bool;
    var phi_1501_: bool;
    var phi_1509_: bool;
    var phi_1518_: bool;
    var phi_1557_: bool;
    var phi_1565_: bool;
    var phi_1573_: bool;
    var phi_1581_: bool;
    var phi_1589_: bool;
    var phi_1599_: bool;
    var phi_1611_: bool;
    var phi_1691_: bool;
    var phi_1704_: bool;
    var phi_1931_: bool;
    var phi_2009_: bool;
    var phi_2088_: bool;
    var phi_2135_: bool;

    let _e228 = (*limit);
    (*best) = _e228;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.scene))));
    let _e233 = size;
    if (_e233 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e235 = size;
    let _e239 = unnamed_2.scene[(_e235 - 1u)];
    footer = bitcast<vec4<u32>>(_e239);
    let _e242 = footer[0u];
    let _e243 = (_e242 == 0u);
    phi_1371_ = _e243;
    if !(_e243) {
        let _e246 = footer[0u];
        phi_1371_ = (_e246 > 64u);
    }
    let _e249 = phi_1371_;
    phi_1380_ = _e249;
    if !(_e249) {
        let _e251 = size;
        let _e253 = footer[0u];
        phi_1380_ = (_e251 <= (4u * _e253));
    }
    let _e257 = phi_1380_;
    phi_1389_ = _e257;
    if !(_e257) {
        let _e260 = footer[1u];
        let _e261 = size;
        phi_1389_ = (_e260 > (_e261 / 2u));
    }
    let _e265 = phi_1389_;
    phi_1397_ = _e265;
    if !(_e265) {
        let _e268 = footer[2u];
        phi_1397_ = (_e268 != 826688595u);
    }
    let _e271 = phi_1397_;
    if _e271 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e272 = size;
    let _e275 = footer[0u];
    table = ((_e272 - 1u) - (4u * _e275));
    instance = 0u;
    loop {
        let _e278 = instance;
        let _e280 = footer[0u];
        if (_e278 < _e280) {
            let _e282 = table;
            let _e283 = instance;
            row = (_e282 + (4u * _e283));
            let _e286 = row;
            let _e289 = unnamed_2.scene[_e286];
            h_1 = bitcast<vec4<u32>>(_e289);
            let _e291 = row;
            let _e295 = unnamed_2.scene[(_e291 + 1u)];
            r0_ = _e295;
            let _e296 = row;
            let _e300 = unnamed_2.scene[(_e296 + 2u)];
            r1_ = _e300;
            let _e301 = row;
            let _e305 = unnamed_2.scene[(_e301 + 3u)];
            r2_ = _e305;
            let _e306 = r0_;
            if all((_e306.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e310 = r0_;
            let _e311 = _e310.xyz;
            let _e312 = r1_;
            let _e313 = _e312.xyz;
            let _e314 = r2_;
            let _e315 = _e314.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e311.x, _e311.y, _e311.z), vec3<f32>(_e313.x, _e313.y, _e313.z), vec3<f32>(_e315.x, _e315.y, _e315.z));
            let _e329 = (*origin);
            let _e330 = axes;
            let _e333 = r0_[3u];
            let _e335 = r1_[3u];
            let _e337 = r2_[3u];
            p_2 = ((_e329 * _e330) + vec3<f32>(_e333, _e335, _e337));
            let _e340 = (*direction);
            let _e341 = axes;
            d = (_e340 * _e341);
            let _e344 = h_1[0u];
            let _e345 = size;
            let _e347 = (_e344 >= (_e345 - 3u));
            phi_1501_ = _e347;
            if !(_e347) {
                let _e350 = h_1[2u];
                let _e351 = size;
                phi_1501_ = (_e350 >= _e351);
            }
            let _e354 = phi_1501_;
            phi_1509_ = _e354;
            if !(_e354) {
                let _e357 = h_1[3u];
                let _e358 = size;
                phi_1509_ = (_e357 >= _e358);
            }
            let _e361 = phi_1509_;
            phi_1518_ = _e361;
            if !(_e361) {
                let _e364 = h_1[1u];
                let _e366 = footer[1u];
                phi_1518_ = (_e364 >= _e366);
            }
            let _e369 = phi_1518_;
            if _e369 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e371 = h_1[0u];
            let _e375 = unnamed_2.scene[(_e371 + 1u)];
            grid = _e375;
            let _e377 = h_1[0u];
            let _e381 = unnamed_2.scene[(_e377 + 2u)];
            dims = bitcast<vec4<u32>>(_e381);
            let _e384 = grid[3u];
            width = _e384;
            let _e385 = p_2;
            let _e386 = grid;
            let _e389 = width;
            start = ((_e385 - _e386.xyz) / vec3(_e389));
            let _e392 = width;
            let _e394 = !((_e392 > 0f));
            phi_1557_ = _e394;
            if !(_e394) {
                let _e396 = start;
                param_13 = _e396;
                let _e397 = nanBits_u0028_vf3_u003b((&param_13));
                phi_1557_ = any(_e397);
            }
            let _e400 = phi_1557_;
            phi_1565_ = _e400;
            if !(_e400) {
                let _e402 = start;
                param_14 = _e402;
                let _e403 = infiniteBits_u0028_vf3_u003b((&param_14));
                phi_1565_ = any(_e403);
            }
            let _e406 = phi_1565_;
            phi_1573_ = _e406;
            if !(_e406) {
                let _e408 = d;
                param_15 = _e408;
                let _e409 = nanBits_u0028_vf3_u003b((&param_15));
                phi_1573_ = any(_e409);
            }
            let _e412 = phi_1573_;
            phi_1581_ = _e412;
            if !(_e412) {
                let _e414 = d;
                param_16 = _e414;
                let _e415 = infiniteBits_u0028_vf3_u003b((&param_16));
                phi_1581_ = any(_e415);
            }
            let _e418 = phi_1581_;
            phi_1589_ = _e418;
            if !(_e418) {
                let _e420 = dims;
                phi_1589_ = any((_e420.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e425 = phi_1589_;
            phi_1599_ = _e425;
            if !(_e425) {
                let _e427 = dims;
                phi_1599_ = any((_e427.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e432 = phi_1599_;
            phi_1611_ = _e432;
            if !(_e432) {
                let _e435 = dims[3u];
                let _e437 = footer[1u];
                let _e439 = h_1[1u];
                phi_1611_ = (_e435 > (_e437 - _e439));
            }
            let _e443 = phi_1611_;
            if _e443 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e444 = width;
            let _e446 = d;
            let _e447 = d;
            inv = (vec3(_e444) / select(_e446, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e447 == vec3<f32>(0f, 0f, 0f))));
            let _e451 = start;
            let _e453 = inv;
            nearT = (-(_e451) * _e453);
            let _e455 = dims;
            let _e458 = start;
            let _e460 = inv;
            farT = ((vec3<f32>(_e455.xyz) - _e458) * _e460);
            let _e462 = nearT;
            let _e463 = farT;
            first = min(_e462, _e463);
            let _e465 = nearT;
            let _e466 = farT;
            last = max(_e465, _e466);
            let _e468 = (*epsilon);
            let _e470 = first[0u];
            let _e472 = first[1u];
            let _e474 = first[2u];
            t = max(_e468, max(_e470, max(_e472, _e474)));
            let _e478 = (*best);
            let _e480 = last[0u];
            let _e482 = last[1u];
            let _e484 = last[2u];
            stop = min(_e478, min(_e480, min(_e482, _e484)));
            let _e488 = t;
            let _e489 = stop;
            if (_e488 >= _e489) {
                continue;
            }
            let _e491 = d;
            ad = abs(_e491);
            let _e494 = ad[0u];
            let _e496 = ad[1u];
            let _e497 = (_e494 > _e496);
            phi_1691_ = _e497;
            if _e497 {
                let _e499 = ad[0u];
                let _e501 = ad[2u];
                phi_1691_ = (_e499 > _e501);
            }
            let _e504 = phi_1691_;
            let _e506 = ad[1u];
            let _e508 = ad[0u];
            let _e509 = (_e506 >= _e508);
            phi_1704_ = _e509;
            if _e509 {
                let _e511 = ad[1u];
                let _e513 = ad[2u];
                phi_1704_ = (_e511 > _e513);
            }
            let _e516 = phi_1704_;
            turn_2 = vec2<bool>(_e504, _e516);
            let _e518 = d;
            param_17 = _e518;
            let _e519 = turn_2;
            param_18 = _e519;
            let _e520 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_17), (&param_18));
            aligned = _e520;
            let _e521 = aligned;
            let _e524 = aligned[2u];
            shear = (_e521.xy / vec2(_e524));
            let _e527 = d;
            let _e528 = d;
            norm2_ = dot(_e527, _e528);
            let _e531 = dims[0u];
            let _e534 = dims[1u];
            let _e537 = dims[2u];
            budget = (4u * (((4u + _e531) + _e534) + _e537));
            loop {
                let _e540 = t;
                let _e541 = stop;
                if (_e540 < _e541) {
                    let _e543 = budget;
                    budget = (_e543 - bitcast<u32>(1i));
                    if (_e543 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e547 = start;
                    let _e548 = d;
                    let _e549 = t;
                    let _e550 = width;
                    let _e554 = dims;
                    q_1 = clamp((_e547 + (_e548 * (_e549 / _e550))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e554.xyz));
                    let _e558 = q_1;
                    param_19 = _e558;
                    let _e559 = nanBits_u0028_vf3_u003b((&param_19));
                    if any(_e559) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e561 = q_1;
                    let _e562 = d;
                    lookup = (_e561 + (sign(_e562) * 0.0005f));
                    let _e566 = lookup;
                    let _e569 = dims;
                    cell = min(vec3<u32>(max(_e566, vec3<f32>(0f, 0f, 0f))), (_e569.xyz - vec3(1u)));
                    let _e575 = cell[0u];
                    let _e577 = dims[0u];
                    let _e579 = cell[1u];
                    let _e581 = dims[1u];
                    let _e583 = cell[2u];
                    index = (_e575 + (_e577 * (_e579 + (_e581 * _e583))));
                    let _e589 = h_1[0u];
                    let _e591 = index;
                    slot = ((_e589 + 3u) + (_e591 / 2u));
                    let _e594 = slot;
                    let _e595 = size;
                    if (_e594 >= (_e595 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e598 = slot;
                    let _e601 = unnamed_2.scene[_e598];
                    pair = _e601;
                    let _e602 = index;
                    if ((_e602 & 1u) == 0u) {
                        let _e605 = pair;
                        local_2 = _e605.xy;
                    } else {
                        let _e607 = pair;
                        local_2 = _e607.zw;
                    }
                    let _e609 = local_2;
                    info = _e609;
                    let _e610 = q_1;
                    let _e611 = cell;
                    f = (_e610 - vec3<f32>(_e611));
                    let _e614 = f;
                    let _e617 = width;
                    off = ((_e614 - vec3(0.5f)) * _e617);
                    let _e620 = info[0u];
                    let _e622 = width;
                    radius = max(0f, (abs(_e620) - (0.001f * _e622)));
                    let _e626 = d;
                    let _e627 = off;
                    along = dot(_e626, _e627);
                    let _e629 = radius;
                    let _e630 = radius;
                    let _e632 = off;
                    let _e633 = off;
                    inside = ((_e629 * _e630) - dot(_e632, _e633));
                    let _e636 = inside;
                    if (_e636 > 0f) {
                        let _e638 = inside;
                        let _e639 = norm2_;
                        let _e641 = along;
                        let _e642 = along;
                        let _e646 = along;
                        let _e648 = norm2_;
                        local_3 = ((sqrt(((_e638 * _e639) + (_e641 * _e642))) - _e646) * (0.999995f / _e648));
                    } else {
                        local_3 = 0f;
                    }
                    let _e651 = local_3;
                    safe = _e651;
                    let _e652 = safe;
                    let _e653 = width;
                    if (_e652 > _e653) {
                        let _e655 = safe;
                        let _e656 = t;
                        t = (_e656 + _e655);
                        continue;
                    }
                    let _e659 = info[1u];
                    tagged = bitcast<u32>(_e659);
                    let _e661 = tagged;
                    begin = (_e661 & 2147483647u);
                    let _e663 = index;
                    if ((_e663 & 1u) == 0u) {
                        let _e667 = pair[3u];
                        local_4 = _e667;
                    } else {
                        let _e668 = slot;
                        let _e673 = unnamed_2.scene[(_e668 + 1u)][1u];
                        local_4 = _e673;
                    }
                    let _e674 = local_4;
                    end = (bitcast<u32>(_e674) & 2147483647u);
                    let _e677 = begin;
                    let _e678 = end;
                    let _e679 = (_e677 > _e678);
                    phi_1931_ = _e679;
                    if !(_e679) {
                        let _e681 = end;
                        let _e682 = size;
                        let _e684 = h_1[2u];
                        phi_1931_ = (_e681 > (4u * (_e682 - _e684)));
                    }
                    let _e689 = phi_1931_;
                    if _e689 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e690 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e690);
                    let _e692 = tagged;
                    let _e693 = begin;
                    if (_e692 != _e693) {
                        let _e695 = end;
                        let _e696 = begin;
                        if ((_e695 - _e696) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e699 = lookup;
                        let _e700 = cell;
                        child = min(vec3<u32>(max(((_e699 - vec3<f32>(_e700)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e707 = begin;
                        let _e709 = child[0u];
                        let _e712 = child[1u];
                        let _e716 = child[2u];
                        j_2 = (((_e707 + _e709) + (4u * _e712)) + (16u * _e716));
                        let _e720 = h_1[2u];
                        let _e721 = j_2;
                        let _e724 = j_2;
                        let _e729 = unnamed_2.scene[(_e720 + (_e721 / 4u))][(_e724 % 4u)];
                        range = bitcast<u32>(_e729);
                        let _e731 = range;
                        lo = (_e731 & 65535u);
                        let _e733 = range;
                        hi_1 = (_e733 >> bitcast<u32>(16u));
                        let _e736 = lo;
                        let _e738 = lo;
                        let _e739 = hi_1;
                        let _e741 = ((_e736 < 64u) || (_e738 > _e739));
                        phi_2009_ = _e741;
                        if !(_e741) {
                            let _e743 = hi_1;
                            let _e744 = end;
                            let _e745 = begin;
                            phi_2009_ = (_e743 > (_e744 - _e745));
                        }
                        let _e749 = phi_2009_;
                        if _e749 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e750 = begin;
                        let _e751 = hi_1;
                        end = (_e750 + _e751);
                        let _e753 = lo;
                        let _e754 = begin;
                        begin = (_e754 + _e753);
                        let _e756 = child;
                        let _e758 = boundary;
                        boundary = ((vec3<f32>(_e756) + _e758) * 0.25f);
                    }
                    let _e761 = boundary;
                    let _e762 = f;
                    let _e764 = inv;
                    let _e766 = d;
                    paths = select(((_e761 - _e762) * _e764), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e766 == vec3<f32>(0f, 0f, 0f)));
                    let _e769 = t;
                    let _e771 = paths[0u];
                    let _e773 = paths[1u];
                    let _e775 = paths[2u];
                    let _e780 = width;
                    exitT = ((_e769 + max(0f, min(_e771, min(_e773, _e775)))) + (_e780 * 0.00025f));
                    let _e783 = begin;
                    j_3 = _e783;
                    loop {
                        let _e784 = j_3;
                        let _e785 = end;
                        if (_e784 < _e785) {
                            let _e788 = h_1[2u];
                            let _e789 = j_3;
                            let _e792 = j_3;
                            let _e797 = unnamed_2.scene[(_e788 + (_e789 / 4u))][(_e792 % 4u)];
                            id = bitcast<u32>(_e797);
                            let _e799 = id;
                            let _e801 = dims[3u];
                            let _e802 = (_e799 >= _e801);
                            phi_2088_ = _e802;
                            if !(_e802) {
                                let _e804 = id;
                                let _e805 = size;
                                let _e807 = h_1[3u];
                                phi_2088_ = (_e804 >= ((_e805 - _e807) / 3u));
                            }
                            let _e812 = phi_2088_;
                            if _e812 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e814 = h_1[3u];
                            let _e815 = id;
                            a_1 = (_e814 + (3u * _e815));
                            let _e818 = a_1;
                            let _e819 = a_1;
                            let _e821 = a_1;
                            let _e823 = p_2;
                            param_20 = _e823;
                            let _e824 = turn_2;
                            param_21 = _e824;
                            let _e825 = shear;
                            param_22 = _e825;
                            let _e827 = aligned[2u];
                            param_23 = _e827;
                            let _e830 = unnamed_2.scene[_e818];
                            param_24 = _e830.xyz;
                            let _e834 = unnamed_2.scene[(_e819 + 1u)];
                            param_25 = _e834.xyz;
                            let _e838 = unnamed_2.scene[(_e821 + 2u)];
                            param_26 = _e838.xyz;
                            let _e840 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_20), (&param_21), (&param_22), (&param_23), (&param_24), (&param_25), (&param_26));
                            distance_ = _e840;
                            let _e841 = distance_;
                            let _e842 = (*epsilon);
                            let _e843 = (_e841 >= _e842);
                            phi_2135_ = _e843;
                            if _e843 {
                                let _e844 = distance_;
                                let _e845 = (*best);
                                phi_2135_ = (_e844 < _e845);
                            }
                            let _e848 = phi_2135_;
                            if _e848 {
                                let _e849 = (*anyHit);
                                if _e849 {
                                    let _e850 = j_3;
                                    end = _e850;
                                    let _e851 = t;
                                    stop = _e851;
                                    let _e853 = footer[0u];
                                    instance = _e853;
                                }
                                let _e854 = distance_;
                                (*best) = _e854;
                                let _e856 = h_1[1u];
                                let _e857 = id;
                                found = bitcast<i32>((_e856 + _e857));
                                let _e860 = axes;
                                sdfNormal = _e860;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e861 = j_3;
                            j_3 = (_e861 + bitcast<u32>(1i));
                        }
                    }
                    let _e864 = stop;
                    let _e865 = (*best);
                    stop = min(_e864, _e865);
                    let _e867 = exitT;
                    let _e868 = t;
                    let _e869 = safe;
                    t = max(_e867, (_e868 + _e869));
                    continue;
                } else {
                    break;
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e872 = instance;
            instance = (_e872 + bitcast<u32>(1i));
        }
    }
    let _e875 = found;
    return _e875;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_3: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_7: vec3<f32>;
    var normal: vec3<f32>;
    var denom_1: f32;
    var t_1: f32;
    var q_2: vec3<f32>;
    var phi_2243_: bool;

    let _e158 = (*light).u;
    u_1 = _e158.xyz;
    let _e161 = (*light).v;
    v_7 = _e161.xyz;
    let _e163 = u_1;
    let _e164 = v_7;
    normal = cross(_e163, _e164);
    let _e166 = normal;
    let _e167 = (*d_1);
    denom_1 = dot(_e166, _e167);
    let _e169 = denom_1;
    if (_e169 == 0f) {
        let _e171 = (*limit_1);
        return _e171;
    }
    let _e172 = normal;
    let _e174 = (*light).center;
    let _e176 = (*p_3);
    let _e179 = denom_1;
    t_1 = (dot(_e172, (_e174.xyz - _e176)) / _e179);
    let _e181 = t_1;
    let _e184 = unnamed.originBias[3u];
    let _e187 = t_1;
    let _e188 = (*limit_1);
    if !(((_e181 > (_e184 * 0.004f)) && (_e187 < _e188))) {
        let _e192 = (*limit_1);
        return _e192;
    }
    let _e193 = (*p_3);
    let _e195 = (*light).center;
    let _e198 = t_1;
    let _e199 = (*d_1);
    q_2 = ((_e193 - _e195.xyz) + (_e199 * _e198));
    let _e202 = q_2;
    let _e203 = u_1;
    let _e206 = u_1;
    let _e207 = u_1;
    let _e209 = (abs(dot(_e202, _e203)) <= dot(_e206, _e207));
    phi_2243_ = _e209;
    if _e209 {
        let _e210 = q_2;
        let _e211 = v_7;
        let _e214 = v_7;
        let _e215 = v_7;
        phi_2243_ = (abs(dot(_e210, _e211)) <= dot(_e214, _e215));
    }
    let _e219 = phi_2243_;
    let _e220 = t_1;
    let _e221 = (*limit_1);
    return select(_e221, _e220, _e219);
}

fn panelCount_u0028_() -> u32 {
    let _e149 = unnamed.counts[3u];
    return min(_e149, 8u);
}

fn visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b(source: ptr<function, u32>, start_1: ptr<function, vec3<f32>>, d_2: ptr<function, vec3<f32>>, limit_2: ptr<function, f32>, eps: ptr<function, f32>) -> bool {
    var param_27: vec3<f32>;
    var param_28: vec3<f32>;
    var i: u32;
    var param_29: Panel;
    var param_30: vec3<f32>;
    var param_31: vec3<f32>;
    var param_32: f32;
    var t_2: f32;
    var param_33: vec3<f32>;
    var param_34: vec3<f32>;
    var param_35: f32;
    var param_36: f32;
    var param_37: bool;
    var param_38: f32;
    var phi_2260_: bool;
    var phi_2271_: bool;
    var phi_2312_: bool;

    let _e166 = (*start_1);
    param_27 = _e166;
    let _e167 = nanBits_u0028_vf3_u003b((&param_27));
    let _e168 = any(_e167);
    phi_2260_ = _e168;
    if !(_e168) {
        let _e170 = (*start_1);
        param_28 = _e170;
        let _e171 = infiniteBits_u0028_vf3_u003b((&param_28));
        phi_2260_ = any(_e171);
    }
    let _e174 = phi_2260_;
    phi_2271_ = _e174;
    if !(_e174) {
        let _e176 = (*eps);
        let _e178 = (*limit_2);
        let _e179 = (*eps);
        phi_2271_ = !(((_e176 > 0f) && (_e178 > _e179)));
    }
    let _e184 = phi_2271_;
    if _e184 {
        return false;
    }
    i = 0u;
    loop {
        let _e185 = i;
        let _e186 = panelCount_u0028_();
        if (_e185 < _e186) {
            let _e188 = i;
            let _e189 = (*source);
            let _e190 = (_e188 != _e189);
            phi_2312_ = _e190;
            if _e190 {
                let _e191 = i;
                let _e194 = unnamed.panels[_e191];
                param_29.center = _e194.center;
                param_29.u = _e194.u;
                param_29.v = _e194.v;
                param_29.radiance = _e194.radiance;
                let _e203 = (*start_1);
                param_30 = _e203;
                let _e204 = (*d_2);
                param_31 = _e204;
                let _e205 = (*limit_2);
                param_32 = _e205;
                let _e206 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_29), (&param_30), (&param_31), (&param_32));
                let _e207 = (*limit_2);
                phi_2312_ = (_e206 < _e207);
            }
            let _e210 = phi_2312_;
            if _e210 {
                return false;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e211 = i;
            i = (_e211 + bitcast<u32>(1i));
        }
    }
    let _e214 = (*start_1);
    param_33 = _e214;
    let _e215 = (*d_2);
    param_34 = _e215;
    let _e216 = (*limit_2);
    param_35 = _e216;
    let _e217 = (*eps);
    param_36 = _e217;
    param_37 = true;
    let _e218 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_33), (&param_34), (&param_35), (&param_36), (&param_37), (&param_38));
    let _e219 = param_38;
    t_2 = _e219;
    let _e221 = sdfUnknown;
    return ((_e218 < 0i) && !(_e221));
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e148 = (*x);
    return ((bitcast<u32>(_e148) & 2147483647u) == 2139095040u);
}

fn panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(source_1: ptr<function, u32>, p_4: ptr<function, vec3<f32>>, n_1: ptr<function, vec3<f32>>, target_: ptr<function, vec3<f32>>) -> bool {
    var eps_1: f32;
    var start_2: vec3<f32>;
    var delta: vec3<f32>;
    var r: f32;
    var param_39: f32;
    var param_40: u32;
    var param_41: vec3<f32>;
    var param_42: vec3<f32>;
    var param_43: f32;
    var param_44: f32;
    var phi_2363_: bool;
    var phi_2371_: bool;

    let _e163 = unnamed.originBias[3u];
    eps_1 = (_e163 * 0.004f);
    let _e165 = (*p_4);
    let _e166 = (*n_1);
    let _e167 = eps_1;
    start_2 = (_e165 + (_e166 * (3f * _e167)));
    let _e171 = (*target_);
    let _e172 = start_2;
    delta = (_e171 - _e172);
    let _e174 = delta;
    r = length(_e174);
    let _e176 = eps_1;
    let _e177 = (_e176 > 0f);
    phi_2363_ = _e177;
    if _e177 {
        let _e178 = r;
        let _e179 = eps_1;
        phi_2363_ = (_e178 > (2f * _e179));
    }
    let _e183 = phi_2363_;
    let _e184 = !(_e183);
    phi_2371_ = _e184;
    if !(_e184) {
        let _e186 = r;
        param_39 = _e186;
        let _e187 = infiniteBits_u0028_f1_u003b((&param_39));
        phi_2371_ = _e187;
    }
    let _e189 = phi_2371_;
    if _e189 {
        return false;
    }
    let _e190 = delta;
    let _e191 = r;
    let _e194 = r;
    let _e195 = eps_1;
    let _e197 = (*source_1);
    param_40 = _e197;
    let _e198 = start_2;
    param_41 = _e198;
    param_42 = (_e190 / vec3(_e191));
    param_43 = (_e194 - _e195);
    let _e199 = eps_1;
    param_44 = _e199;
    let _e200 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_40), (&param_41), (&param_42), (&param_43), (&param_44));
    return _e200;
}

fn tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, vEdge: ptr<function, vec3<f32>>, n_2: ptr<function, vec3<f32>>) -> f32 {
    var count: i32;
    var previous: vec3<f32>;
    var prevCos: f32;
    var i_1: i32;
    var v_8: vec3<f32>;
    var indexable: array<vec2<f32>, 4>;
    var indexable_1: array<vec2<f32>, 4>;
    var c_1: f32;
    var clipped: array<vec3<f32>, 8>;
    var a_2: vec3<f32>;
    var sum_1: f32;
    var i_2: i32;
    var b_1: vec3<f32>;
    var axis: vec3<f32>;
    var sine: f32;

    count = 0i;
    let _e166 = (*center);
    let _e167 = (*u_2);
    let _e169 = (*vEdge);
    previous = ((_e166 - _e167) + _e169);
    let _e171 = previous;
    let _e172 = (*n_2);
    prevCos = dot(_e171, _e172);
    i_1 = 0i;
    loop {
        let _e174 = i_1;
        if (_e174 < 4i) {
            let _e176 = (*center);
            let _e177 = i_1;
            indexable = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e180 = indexable[_e177][0u];
            let _e181 = (*u_2);
            let _e184 = i_1;
            indexable_1 = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e187 = indexable_1[_e184][1u];
            let _e188 = (*vEdge);
            v_8 = ((_e176 + (_e181 * _e180)) + (_e188 * _e187));
            let _e191 = v_8;
            let _e192 = (*n_2);
            c_1 = dot(_e191, _e192);
            let _e194 = prevCos;
            let _e196 = c_1;
            if ((_e194 > 0f) != (_e196 > 0f)) {
                let _e199 = count;
                count = (_e199 + 1i);
                let _e201 = previous;
                let _e202 = v_8;
                let _e203 = prevCos;
                let _e204 = prevCos;
                let _e205 = c_1;
                clipped[_e199] = normalize(mix(_e201, _e202, vec3((_e203 / (_e204 - _e205)))));
            }
            let _e212 = c_1;
            if (_e212 > 0f) {
                let _e214 = count;
                count = (_e214 + 1i);
                let _e216 = v_8;
                clipped[_e214] = normalize(_e216);
            }
            let _e219 = v_8;
            previous = _e219;
            let _e220 = c_1;
            prevCos = _e220;
            continue;
        } else {
            break;
        }
        continuing {
            let _e221 = i_1;
            i_1 = (_e221 + 1i);
        }
    }
    let _e223 = count;
    if (_e223 < 3i) {
        return 0f;
    }
    let _e225 = count;
    let _e228 = clipped[(_e225 - 1i)];
    a_2 = _e228;
    sum_1 = 0f;
    i_2 = 0i;
    loop {
        let _e229 = i_2;
        let _e230 = count;
        if (_e229 < _e230) {
            let _e232 = i_2;
            let _e234 = clipped[_e232];
            b_1 = _e234;
            let _e235 = a_2;
            let _e236 = b_1;
            axis = cross(_e235, _e236);
            let _e238 = axis;
            sine = length(_e238);
            let _e240 = sine;
            if (_e240 > 0f) {
                let _e242 = (*n_2);
                let _e243 = axis;
                let _e245 = sine;
                let _e246 = a_2;
                let _e247 = b_1;
                let _e251 = sine;
                let _e253 = sum_1;
                sum_1 = (_e253 + ((dot(_e242, _e243) * atan2(_e245, dot(_e246, _e247))) / _e251));
            }
            let _e255 = b_1;
            a_2 = _e255;
            continue;
        } else {
            break;
        }
        continuing {
            let _e256 = i_2;
            i_2 = (_e256 + 1i);
        }
    }
    let _e258 = sum_1;
    return clamp((abs(_e258) / 6.2831855f), 0f, 1f);
}

fn integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b(source_2: ptr<function, u32>, p_5: ptr<function, vec3<f32>>, n_3: ptr<function, vec3<f32>>, view: ptr<function, vec3<f32>>, material_1: ptr<function, vec4<f32>>, roughnessTag_1: ptr<function, f32>) -> vec3<f32> {
    var light_1: Panel;
    var u_3: vec3<f32>;
    var v_9: vec3<f32>;
    var total: vec3<f32>;
    var y: i32;
    var x_1: i32;
    var target_1: vec3<f32>;
    var weight: f32;
    var param_45: vec3<f32>;
    var param_46: vec3<f32>;
    var param_47: vec3<f32>;
    var param_48: vec3<f32>;
    var param_49: u32;
    var param_50: vec3<f32>;
    var param_51: vec3<f32>;
    var param_52: vec3<f32>;
    var param_53: vec4<f32>;
    var param_54: f32;
    var param_55: vec3<f32>;
    var param_56: vec3<f32>;
    var param_57: vec3<f32>;
    var phi_2766_: bool;

    let _e174 = (*source_2);
    let _e177 = unnamed.panels[_e174];
    light_1.center = _e177.center;
    light_1.u = _e177.u;
    light_1.v = _e177.v;
    light_1.radiance = _e177.radiance;
    let _e187 = light_1.u;
    u_3 = (_e187.xyz / vec3(4f));
    let _e192 = light_1.v;
    v_9 = (_e192.xyz / vec3(4f));
    let _e196 = u_3;
    let _e197 = v_9;
    let _e201 = light_1.center;
    let _e203 = (*p_5);
    let _e209 = unnamed.originBias[3u];
    if (abs(dot(normalize(cross(_e196, _e197)), (_e201.xyz - _e203))) < (_e209 * 0.00004f)) {
        return vec3<f32>(0f, 0f, 0f);
    }
    total = vec3<f32>(0f, 0f, 0f);
    y = 0i;
    loop {
        let _e212 = y;
        if (_e212 < 4i) {
            x_1 = 0i;
            loop {
                let _e214 = x_1;
                if (_e214 < 4i) {
                    let _e217 = light_1.center;
                    let _e219 = x_1;
                    let _e223 = u_3;
                    let _e226 = y;
                    let _e230 = v_9;
                    target_1 = ((_e217.xyz + (_e223 * f32(((2i * _e219) - 3i)))) + (_e230 * f32(((2i * _e226) - 3i))));
                    let _e233 = target_1;
                    let _e234 = (*p_5);
                    param_45 = (_e233 - _e234);
                    let _e236 = u_3;
                    param_46 = _e236;
                    let _e237 = v_9;
                    param_47 = _e237;
                    let _e238 = (*n_3);
                    param_48 = _e238;
                    let _e239 = tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_45), (&param_46), (&param_47), (&param_48));
                    weight = _e239;
                    let _e240 = weight;
                    let _e241 = (_e240 > 0f);
                    phi_2766_ = _e241;
                    if _e241 {
                        let _e242 = (*source_2);
                        param_49 = _e242;
                        let _e243 = (*p_5);
                        param_50 = _e243;
                        let _e244 = (*n_3);
                        param_51 = _e244;
                        let _e245 = target_1;
                        param_52 = _e245;
                        let _e246 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_49), (&param_50), (&param_51), (&param_52));
                        phi_2766_ = _e246;
                    }
                    let _e248 = phi_2766_;
                    if _e248 {
                        let _e249 = weight;
                        let _e250 = target_1;
                        let _e251 = (*p_5);
                        let _e254 = (*material_1);
                        param_53 = _e254;
                        let _e255 = (*roughnessTag_1);
                        param_54 = _e255;
                        let _e256 = (*n_3);
                        param_55 = _e256;
                        let _e257 = (*view);
                        param_56 = _e257;
                        param_57 = normalize((_e250 - _e251));
                        let _e258 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_53), (&param_54), (&param_55), (&param_56), (&param_57));
                        let _e260 = total;
                        total = (_e260 + (_e258 * _e249));
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e262 = x_1;
                    x_1 = (_e262 + 1i);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e264 = y;
            y = (_e264 + 1i);
        }
    }
    let _e266 = total;
    return _e266;
}

fn rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b(light_2: ptr<function, Panel>, p_6: ptr<function, vec3<f32>>) -> f32 {
    var u_4: vec3<f32>;
    var v_10: vec3<f32>;
    var q_3: vec3<f32>;
    var nearest: vec3<f32>;
    var radial: f32;
    var window: f32;

    let _e157 = (*light_2).center[3u];
    if (_e157 == 0f) {
        return 1f;
    }
    let _e160 = (*light_2).u;
    u_4 = _e160.xyz;
    let _e163 = (*light_2).v;
    v_10 = _e163.xyz;
    let _e165 = (*p_6);
    let _e167 = (*light_2).center;
    q_3 = (_e165 - _e167.xyz);
    let _e170 = q_3;
    let _e171 = u_4;
    let _e172 = v_10;
    if (dot(_e170, cross(_e171, _e172)) <= 0f) {
        return 0f;
    }
    let _e176 = q_3;
    let _e177 = u_4;
    let _e178 = q_3;
    let _e179 = u_4;
    let _e181 = u_4;
    let _e182 = u_4;
    let _e188 = v_10;
    let _e189 = q_3;
    let _e190 = v_10;
    let _e192 = v_10;
    let _e193 = v_10;
    nearest = ((_e176 - (_e177 * clamp((dot(_e178, _e179) / dot(_e181, _e182)), -1f, 1f))) - (_e188 * clamp((dot(_e189, _e190) / dot(_e192, _e193)), -1f, 1f)));
    let _e199 = nearest;
    let _e200 = nearest;
    let _e204 = (*light_2).center[3u];
    let _e207 = (*light_2).center[3u];
    radial = (dot(_e199, _e200) / (_e204 * _e207));
    let _e210 = radial;
    let _e211 = radial;
    window = max(0f, (1f - (_e210 * _e211)));
    let _e215 = window;
    let _e216 = window;
    return (_e215 * _e216);
}

fn hitPanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b_vf2_u003b(source_3: ptr<function, u32>, p_7: ptr<function, vec3<f32>>, n_4: ptr<function, vec3<f32>>, view_1: ptr<function, vec3<f32>>, material_2: ptr<function, vec4<f32>>, roughnessTag_2: ptr<function, f32>, random: ptr<function, vec2<f32>>) -> vec3<f32> {
    var panel: Panel;
    var window_1: f32;
    var param_58: Panel;
    var param_59: vec3<f32>;
    var u_5: vec3<f32>;
    var v_11: vec3<f32>;
    var center_1: vec3<f32>;
    var q_4: vec3<f32>;
    var nearest_1: vec3<f32>;
    var param_60: u32;
    var param_61: vec3<f32>;
    var param_62: vec3<f32>;
    var param_63: vec3<f32>;
    var param_64: vec4<f32>;
    var param_65: f32;
    var target_2: vec3<f32>;
    var delta_1: vec3<f32>;
    var r2_1: f32;
    var l_1: vec3<f32>;
    var weight_1: f32;
    var param_66: u32;
    var param_67: vec3<f32>;
    var param_68: vec3<f32>;
    var param_69: vec3<f32>;
    var local_5: vec3<f32>;
    var param_70: vec4<f32>;
    var param_71: f32;
    var param_72: vec3<f32>;
    var param_73: vec3<f32>;
    var param_74: vec3<f32>;
    var phi_3861_: bool;

    let _e184 = (*source_3);
    let _e187 = unnamed.panels[_e184];
    panel.center = _e187.center;
    panel.u = _e187.u;
    panel.v = _e187.v;
    panel.radiance = _e187.radiance;
    let _e196 = panel;
    param_58 = _e196;
    let _e197 = (*p_7);
    param_59 = _e197;
    let _e198 = rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b((&param_58), (&param_59));
    window_1 = _e198;
    let _e199 = window_1;
    if (_e199 == 0f) {
        return vec3<f32>(0f, 0f, 0f);
    }
    let _e202 = panel.u;
    u_5 = _e202.xyz;
    let _e205 = panel.v;
    v_11 = _e205.xyz;
    let _e208 = panel.center;
    center_1 = _e208.xyz;
    let _e210 = (*p_7);
    let _e211 = center_1;
    q_4 = (_e210 - _e211);
    let _e213 = q_4;
    let _e214 = u_5;
    let _e215 = q_4;
    let _e216 = u_5;
    let _e218 = u_5;
    let _e219 = u_5;
    let _e225 = v_11;
    let _e226 = q_4;
    let _e227 = v_11;
    let _e229 = v_11;
    let _e230 = v_11;
    nearest_1 = ((_e213 - (_e214 * clamp((dot(_e215, _e216) / dot(_e218, _e219)), -1f, 1f))) - (_e225 * clamp((dot(_e226, _e227) / dot(_e229, _e230)), -1f, 1f)));
    let _e236 = nearest_1;
    let _e237 = nearest_1;
    let _e239 = u_5;
    let _e240 = u_5;
    let _e242 = v_11;
    let _e243 = v_11;
    if (dot(_e236, _e237) < max(dot(_e239, _e240), dot(_e242, _e243))) {
        let _e247 = window_1;
        let _e248 = (*source_3);
        param_60 = _e248;
        let _e249 = (*p_7);
        param_61 = _e249;
        let _e250 = (*n_4);
        param_62 = _e250;
        let _e251 = (*view_1);
        param_63 = _e251;
        let _e252 = (*material_2);
        param_64 = _e252;
        let _e253 = (*roughnessTag_2);
        param_65 = _e253;
        let _e254 = integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_60), (&param_61), (&param_62), (&param_63), (&param_64), (&param_65));
        return (_e254 * _e247);
    }
    let _e256 = center_1;
    let _e258 = (*random)[0u];
    let _e261 = u_5;
    let _e265 = (*random)[1u];
    let _e268 = v_11;
    target_2 = ((_e256 + (_e261 * ((2f * _e258) - 1f))) + (_e268 * ((2f * _e265) - 1f)));
    let _e271 = target_2;
    let _e272 = (*p_7);
    delta_1 = (_e271 - _e272);
    let _e274 = delta_1;
    let _e275 = delta_1;
    r2_1 = dot(_e274, _e275);
    let _e277 = delta_1;
    let _e278 = r2_1;
    l_1 = (_e277 * inverseSqrt(_e278));
    let _e281 = (*n_4);
    let _e282 = l_1;
    let _e286 = l_1;
    let _e287 = u_5;
    let _e288 = v_11;
    let _e293 = r2_1;
    weight_1 = (((4f * max(dot(_e281, _e282), 0f)) * abs(dot(_e286, cross(_e287, _e288)))) / (3.1415927f * _e293));
    let _e296 = weight_1;
    let _e297 = (_e296 > 0f);
    phi_3861_ = _e297;
    if _e297 {
        let _e298 = (*source_3);
        param_66 = _e298;
        let _e299 = (*p_7);
        param_67 = _e299;
        let _e300 = (*n_4);
        param_68 = _e300;
        let _e301 = target_2;
        param_69 = _e301;
        let _e302 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_66), (&param_67), (&param_68), (&param_69));
        phi_3861_ = _e302;
    }
    let _e304 = phi_3861_;
    if _e304 {
        let _e305 = window_1;
        let _e306 = weight_1;
        let _e308 = (*material_2);
        param_70 = _e308;
        let _e309 = (*roughnessTag_2);
        param_71 = _e309;
        let _e310 = (*n_4);
        param_72 = _e310;
        let _e311 = (*view_1);
        param_73 = _e311;
        let _e312 = l_1;
        param_74 = _e312;
        let _e313 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_70), (&param_71), (&param_72), (&param_73), (&param_74));
        local_5 = (_e313 * (_e305 * _e306));
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e315 = local_5;
    return _e315;
}

fn analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b(p_8: ptr<function, vec3<f32>>, n_5: ptr<function, vec3<f32>>, view_2: ptr<function, vec3<f32>>, material_3: ptr<function, vec4<f32>>, roughnessTag_3: ptr<function, f32>) -> vec3<f32> {
    var result: vec3<f32>;
    var l_2: vec3<f32>;
    var nl_1: f32;
    var eps_2: f32;
    var param_75: u32;
    var param_76: vec3<f32>;
    var param_77: vec3<f32>;
    var param_78: f32;
    var param_79: f32;
    var param_80: vec4<f32>;
    var param_81: f32;
    var param_82: vec3<f32>;
    var param_83: vec3<f32>;
    var param_84: vec3<f32>;
    var count_1: u32;
    var i_3: u32;
    var light_3: Panel;
    var delta_2: vec3<f32>;
    var r2_2: f32;
    var radius_1: f32;
    var radial_1: f32;
    var window_2: f32;
    var weight_2: f32;
    var param_85: u32;
    var param_86: vec3<f32>;
    var param_87: vec3<f32>;
    var param_88: vec3<f32>;
    var param_89: vec4<f32>;
    var param_90: f32;
    var param_91: vec3<f32>;
    var param_92: vec3<f32>;
    var param_93: vec3<f32>;
    var phi_2899_: bool;
    var phi_2920_: bool;
    var phi_2996_: bool;
    var phi_3058_: bool;
    var phi_3071_: bool;

    result = vec3<f32>(0f, 0f, 0f);
    let _e185 = unnamed.sunDirection;
    l_2 = _e185.xyz;
    let _e187 = (*n_5);
    let _e188 = l_2;
    nl_1 = dot(_e187, _e188);
    let _e192 = unnamed.originBias[3u];
    eps_2 = (_e192 * 0.004f);
    let _e195 = unnamed.sunLuxCount;
    let _e199 = nl_1;
    let _e201 = (any((_e195.xyz > vec3<f32>(0f, 0f, 0f))) && (_e199 > 0f));
    phi_2899_ = _e201;
    if _e201 {
        let _e202 = l_2;
        let _e203 = l_2;
        phi_2899_ = (abs((dot(_e202, _e203) - 1f)) < 0.001f);
    }
    let _e209 = phi_2899_;
    let _e210 = eps_2;
    let _e212 = (_e209 && (_e210 > 0f));
    phi_2920_ = _e212;
    if _e212 {
        let _e213 = (*p_8);
        let _e214 = (*n_5);
        let _e215 = eps_2;
        param_75 = 8u;
        param_76 = (_e213 + (_e214 * (3f * _e215)));
        let _e219 = l_2;
        param_77 = _e219;
        param_78 = 0x1.fffffep+127f;
        let _e220 = eps_2;
        param_79 = _e220;
        let _e221 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_75), (&param_76), (&param_77), (&param_78), (&param_79));
        phi_2920_ = _e221;
    }
    let _e223 = phi_2920_;
    if _e223 {
        let _e225 = unnamed.sunLuxCount;
        let _e227 = nl_1;
        let _e230 = (*material_3);
        param_80 = _e230;
        let _e231 = (*roughnessTag_3);
        param_81 = _e231;
        let _e232 = (*n_5);
        param_82 = _e232;
        let _e233 = (*view_2);
        param_83 = _e233;
        let _e234 = l_2;
        param_84 = _e234;
        let _e235 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_80), (&param_81), (&param_82), (&param_83), (&param_84));
        let _e237 = result;
        result = (_e237 + ((_e225.xyz * (_e227 / 3.1415927f)) * _e235));
    }
    let _e241 = unnamed.sunLuxCount[3u];
    let _e243 = panelCount_u0028_();
    count_1 = min(bitcast<u32>(_e241), (8u - _e243));
    i_3 = 0u;
    loop {
        let _e246 = i_3;
        let _e247 = count_1;
        if (_e246 < _e247) {
            let _e249 = i_3;
            let _e253 = unnamed.panels[(7u - _e249)];
            light_3.center = _e253.center;
            light_3.u = _e253.u;
            light_3.v = _e253.v;
            light_3.radiance = _e253.radiance;
            let _e263 = light_3.center;
            let _e265 = (*p_8);
            delta_2 = (_e263.xyz - _e265);
            let _e267 = delta_2;
            let _e268 = delta_2;
            r2_2 = dot(_e267, _e268);
            let _e272 = light_3.center[3u];
            radius_1 = _e272;
            let _e273 = r2_2;
            let _e274 = (_e273 > 0f);
            phi_2996_ = _e274;
            if _e274 {
                let _e275 = r2_2;
                let _e276 = radius_1;
                let _e277 = radius_1;
                phi_2996_ = (_e275 < (_e276 * _e277));
            }
            let _e281 = phi_2996_;
            if !(_e281) {
                continue;
            }
            let _e283 = delta_2;
            let _e284 = r2_2;
            l_2 = (_e283 * inverseSqrt(_e284));
            let _e287 = (*n_5);
            let _e288 = l_2;
            nl_1 = max(dot(_e287, _e288), 0f);
            let _e291 = r2_2;
            let _e292 = radius_1;
            let _e293 = radius_1;
            radial_1 = (_e291 / (_e292 * _e293));
            let _e296 = radial_1;
            let _e297 = radial_1;
            window_2 = (1f - (_e296 * _e297));
            let _e300 = nl_1;
            let _e301 = window_2;
            let _e303 = window_2;
            let _e305 = r2_2;
            weight_2 = (((_e300 * _e301) * _e303) / (3.1415927f * max(_e305, 0.01f)));
            let _e311 = light_3.v[1u];
            if (_e311 != 0f) {
                let _e315 = light_3.v[0u];
                let _e318 = light_3.u[3u];
                let _e319 = l_2;
                let _e322 = light_3.u;
                let _e326 = weight_2;
                weight_2 = (_e326 * smoothstep(_e315, _e318, dot(-(_e319), _e322.xyz)));
            }
            let _e328 = weight_2;
            let _e329 = (_e328 > 0f);
            phi_3058_ = _e329;
            if _e329 {
                let _e331 = light_3.radiance;
                phi_3058_ = any((_e331.xyz > vec3<f32>(0f, 0f, 0f)));
            }
            let _e336 = phi_3058_;
            phi_3071_ = _e336;
            if _e336 {
                param_85 = 8u;
                let _e337 = (*p_8);
                param_86 = _e337;
                let _e338 = (*n_5);
                param_87 = _e338;
                let _e340 = light_3.center;
                param_88 = _e340.xyz;
                let _e342 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_85), (&param_86), (&param_87), (&param_88));
                phi_3071_ = _e342;
            }
            let _e344 = phi_3071_;
            if _e344 {
                let _e346 = light_3.radiance;
                let _e348 = weight_2;
                let _e350 = (*material_3);
                param_89 = _e350;
                let _e351 = (*roughnessTag_3);
                param_90 = _e351;
                let _e352 = (*n_5);
                param_91 = _e352;
                let _e353 = (*view_2);
                param_92 = _e353;
                let _e354 = l_2;
                param_93 = _e354;
                let _e355 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_89), (&param_90), (&param_91), (&param_92), (&param_93));
                let _e357 = result;
                result = (_e357 + ((_e346.xyz * _e348) * _e355));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e359 = i_3;
            i_3 = (_e359 + bitcast<u32>(1i));
        }
    }
    let _e362 = result;
    return _e362;
}

fn hitAmbient_u0028_() -> vec3<f32> {
    var local_6: vec3<f32>;

    let _e150 = unnamed.sky[3u];
    if (_e150 == 0f) {
        let _e153 = unnamed.sky;
        local_6 = _e153.xyz;
    } else {
        local_6 = vec3<f32>(0f, 0f, 0f);
    }
    let _e155 = local_6;
    return _e155;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e148 = unnamed.counts;
    return clamp(_e148.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e148 = gridSize_u0028_();
    s_1 = _e148;
    let _e150 = s_1[0u];
    let _e152 = s_1[1u];
    let _e155 = s_1[2u];
    return ((_e150 * _e152) * _e155);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_7: vec4<u32>;

    let _e149 = (*level);
    if (_e149 == 0u) {
        let _e152 = unnamed.nearRing;
        local_7 = _e152;
    } else {
        let _e154 = unnamed.farRing;
        local_7 = _e154;
    }
    let _e155 = local_7;
    let _e157 = gridSize_u0028_();
    return (_e155.xyz % _e157);
}

fn nonzeroSign_u0028_vf2_u003b(v_12: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e148 = (*v_12);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e148 >= vec2<f32>(0f, 0f)));
}

fn octEncode_u0028_vf3_u003b(n_6: ptr<function, vec3<f32>>) -> vec2<f32> {
    var local_8: vec2<f32>;
    var param_94: vec2<f32>;

    let _e150 = (*n_6);
    let _e154 = (*n_6);
    (*n_6) = (_e154 / vec3(max(dot(abs(_e150), vec3<f32>(1f, 1f, 1f)), 0.0000000001f)));
    let _e158 = (*n_6)[2u];
    if (_e158 < 0f) {
        let _e160 = (*n_6);
        let _e165 = (*n_6);
        param_94 = _e165.xy;
        let _e167 = nonzeroSign_u0028_vf2_u003b((&param_94));
        local_8 = ((vec2(1f) - abs(_e160.yx)) * _e167);
    } else {
        let _e169 = (*n_6);
        local_8 = _e169.xy;
    }
    let _e171 = local_8;
    return _e171;
}

fn octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b(n_7: ptr<function, vec3<f32>>, size_1: ptr<function, u32>, ids: ptr<function, vec4<u32>>, weights: ptr<function, vec4<f32>>) {
    var p_9: vec2<f32>;
    var param_95: vec3<f32>;
    var lo_1: vec2<u32>;
    var f_1: vec2<f32>;
    var stride: u32;

    let _e156 = (*n_7);
    param_95 = _e156;
    let _e157 = octEncode_u0028_vf3_u003b((&param_95));
    let _e161 = (*size_1);
    p_9 = ((((_e157 * 0.5f) + vec2(0.5f)) * f32(_e161)) + vec2(0.5f));
    let _e166 = p_9;
    lo_1 = vec2<u32>(_e166);
    let _e168 = p_9;
    f_1 = fract(_e168);
    let _e170 = (*size_1);
    stride = (_e170 + 2u);
    let _e173 = lo_1[0u];
    let _e174 = stride;
    let _e176 = lo_1[1u];
    let _e179 = stride;
    let _e180 = stride;
    (*ids) = (vec4((_e173 + (_e174 * _e176))) + vec4<u32>(0u, 1u, _e179, (_e180 + 1u)));
    let _e186 = f_1[0u];
    let _e189 = f_1[1u];
    let _e193 = f_1[0u];
    let _e195 = f_1[1u];
    let _e199 = f_1[0u];
    let _e202 = f_1[1u];
    let _e205 = f_1[0u];
    let _e207 = f_1[1u];
    (*weights) = vec4<f32>(((1f - _e186) * (1f - _e189)), (_e193 * (1f - _e195)), ((1f - _e199) * _e202), (_e205 * _e207));
    return;
}

fn nanBits_u0028_vf4_u003b(v_13: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e148 = (*v_13);
    return ((bitcast<vec4<u32>>(_e148) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_14: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e148 = (*v_14);
    return ((bitcast<vec4<u32>>(_e148) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_96: vec4<f32>;
    var param_97: vec4<f32>;
    var param_98: vec4<f32>;
    var phi_596_: bool;
    var phi_602_: bool;
    var phi_611_: bool;
    var phi_620_: bool;
    var phi_630_: bool;

    let _e151 = unnamed.stepLimit;
    let _e153 = all((_e151 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_596_ = _e153;
    if _e153 {
        let _e155 = unnamed.stepLimit;
        param_96 = _e155;
        let _e156 = infiniteBits_u0028_vf4_u003b((&param_96));
        phi_596_ = !(any(_e156));
    }
    let _e160 = phi_596_;
    phi_602_ = _e160;
    if _e160 {
        let _e163 = unnamed.originBias[3u];
        phi_602_ = (_e163 > 0f);
    }
    let _e166 = phi_602_;
    phi_611_ = _e166;
    if _e166 {
        let _e168 = unnamed.originBias;
        param_97 = _e168;
        let _e169 = nanBits_u0028_vf4_u003b((&param_97));
        phi_611_ = !(any(_e169));
    }
    let _e173 = phi_611_;
    phi_620_ = _e173;
    if _e173 {
        let _e175 = unnamed.originBias;
        param_98 = _e175;
        let _e176 = infiniteBits_u0028_vf4_u003b((&param_98));
        phi_620_ = !(any(_e176));
    }
    let _e180 = phi_620_;
    phi_630_ = _e180;
    if _e180 {
        let _e183 = unnamed.stepLimit[3u];
        let _e186 = unnamed.originBias[3u];
        phi_630_ = (_e183 > (_e186 * 0.004f));
    }
    let _e190 = phi_630_;
    return _e190;
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_9: vec4<f32>;

    let _e149 = (*level_1);
    if (_e149 == 0u) {
        let _e152 = unnamed.stepLimit;
        local_9 = _e152;
    } else {
        let _e154 = unnamed.farStepLimit;
        local_9 = _e154;
    }
    let _e155 = local_9;
    return _e155;
}

fn levelOrigin_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_10: vec4<f32>;

    let _e149 = (*level_2);
    if (_e149 == 0u) {
        let _e152 = unnamed.originBias;
        local_10 = _e152;
    } else {
        let _e154 = unnamed.farOriginBias;
        local_10 = _e154;
    }
    let _e155 = local_10;
    return _e155;
}

fn gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b(p_10: ptr<function, vec3<f32>>, n_8: ptr<function, vec3<f32>>, surfaceBias: ptr<function, vec3<f32>>, level_3: ptr<function, u32>, edge: ptr<function, f32>) -> vec4<f32> {
    var origin_1: vec4<f32>;
    var param_99: u32;
    var stepM: vec4<f32>;
    var param_100: u32;
    var indirect: vec3<f32>;
    var weightSum: f32;
    var param_101: vec3<f32>;
    var param_102: vec3<f32>;
    var param_103: vec3<f32>;
    var param_104: vec3<f32>;
    var size_2: vec3<u32>;
    var local_11: vec3<f32>;
    var tolerance: vec3<f32>;
    var boundary_1: vec3<f32>;
    var biased: vec3<f32>;
    var cell_1: vec3<f32>;
    var base: vec3<i32>;
    var f_2: vec3<f32>;
    var lightIds: vec4<u32>;
    var lightWeights: vec4<f32>;
    var param_105: vec3<f32>;
    var param_106: u32;
    var param_107: vec4<u32>;
    var param_108: vec4<f32>;
    var lo_2: vec3<u32>;
    var hi_2: vec3<u32>;
    var levelBase: u32;
    var param_109: u32;
    var pitch: vec3<u32>;
    var i_4: u32;
    var offset: vec3<i32>;
    var ijk: vec3<i32>;
    var coord: vec3<u32>;
    var slot_1: u32;
    var probe_2: u32;
    var start_3: u32;
    var data: vec4<f32>;
    var probeLocal: vec3<f32>;
    var delta_3: vec3<f32>;
    var distanceToProbe: f32;
    var dir: vec3<f32>;
    var visIds: vec4<u32>;
    var visWeights: vec4<f32>;
    var param_110: vec3<f32>;
    var param_111: u32;
    var param_112: vec4<u32>;
    var param_113: vec4<f32>;
    var moments: vec2<f32>;
    var bounce: vec3<f32>;
    var j_4: u32;
    var variance: f32;
    var beyond: f32;
    var visibility_1: f32;
    var local_12: f32;
    var trilinear: vec3<f32>;
    var toProbe: vec3<f32>;
    var wrap: f32;
    var w_1: f32;
    var mean: vec3<f32>;
    var phi_654_: bool;
    var phi_662_: bool;
    var phi_670_: bool;
    var phi_706_: bool;
    var phi_726_: bool;

    let _e211 = (*level_3);
    param_99 = _e211;
    let _e212 = levelOrigin_u0028_u1_u003b((&param_99));
    origin_1 = _e212;
    let _e213 = (*level_3);
    param_100 = _e213;
    let _e214 = levelStep_u0028_u1_u003b((&param_100));
    stepM = _e214;
    (*edge) = 0f;
    indirect = vec3<f32>(0f, 0f, 0f);
    weightSum = 0f;
    let _e215 = (*p_10);
    param_101 = _e215;
    let _e216 = nanBits_u0028_vf3_u003b((&param_101));
    let _e217 = any(_e216);
    phi_654_ = _e217;
    if !(_e217) {
        let _e219 = (*p_10);
        param_102 = _e219;
        let _e220 = infiniteBits_u0028_vf3_u003b((&param_102));
        phi_654_ = any(_e220);
    }
    let _e223 = phi_654_;
    phi_662_ = _e223;
    if !(_e223) {
        let _e225 = (*n_8);
        param_103 = _e225;
        let _e226 = nanBits_u0028_vf3_u003b((&param_103));
        phi_662_ = any(_e226);
    }
    let _e229 = phi_662_;
    phi_670_ = _e229;
    if !(_e229) {
        let _e231 = (*n_8);
        param_104 = _e231;
        let _e232 = infiniteBits_u0028_vf3_u003b((&param_104));
        phi_670_ = any(_e232);
    }
    let _e235 = phi_670_;
    if _e235 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e236 = gridSize_u0028_();
    size_2 = _e236;
    let _e237 = (*p_10);
    let _e238 = origin_1;
    local_11 = (_e237 - _e238.xyz);
    let _e241 = stepM;
    let _e244 = origin_1;
    tolerance = max((_e241.xyz * 0.00001f), (abs(_e244.xyz) * 0.00000024f));
    let _e249 = validGrid_u0028_();
    let _e250 = !(_e249);
    phi_706_ = _e250;
    if !(_e250) {
        let _e252 = local_11;
        let _e254 = origin_1[3u];
        let _e257 = tolerance;
        phi_706_ = any((_e252 < (vec3(-(_e254)) - _e257)));
    }
    let _e262 = phi_706_;
    phi_726_ = _e262;
    if !(_e262) {
        let _e264 = local_11;
        let _e265 = stepM;
        let _e267 = size_2;
        let _e273 = origin_1[3u];
        let _e276 = tolerance;
        phi_726_ = any((_e264 > (((_e265.xyz * vec3<f32>((_e267 - vec3(1u)))) + vec3(_e273)) + _e276)));
    }
    let _e281 = phi_726_;
    if _e281 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e282 = local_11;
    let _e284 = origin_1[3u];
    let _e287 = stepM;
    let _e289 = size_2;
    let _e295 = origin_1[3u];
    let _e298 = local_11;
    let _e301 = stepM;
    boundary_1 = (min((_e282 + vec3(_e284)), (((_e287.xyz * vec3<f32>((_e289 - vec3(1u)))) + vec3(_e295)) - _e298)) / _e301.xyz);
    let _e305 = boundary_1[0u];
    let _e307 = boundary_1[1u];
    let _e309 = boundary_1[2u];
    (*edge) = clamp(min(_e305, min(_e307, _e309)), 0f, 1f);
    let _e313 = local_11;
    let _e314 = (*surfaceBias);
    let _e316 = origin_1[3u];
    biased = (_e313 + (_e314 * _e316));
    let _e319 = biased;
    let _e320 = stepM;
    let _e323 = size_2;
    cell_1 = clamp((_e319 / _e320.xyz), vec3<f32>(0f, 0f, 0f), vec3<f32>((_e323 - vec3(1u))));
    let _e328 = cell_1;
    let _e330 = size_2;
    base = min(vec3<i32>(_e328), bitcast<vec3<i32>>((_e330 - vec3(2u))));
    let _e335 = cell_1;
    let _e336 = base;
    f_2 = (_e335 - vec3<f32>(_e336));
    let _e339 = (*n_8);
    param_105 = _e339;
    param_106 = 6u;
    octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_105), (&param_106), (&param_107), (&param_108));
    let _e340 = param_107;
    lightIds = _e340;
    let _e341 = param_108;
    lightWeights = _e341;
    let _e342 = base;
    lo_2 = bitcast<vec3<u32>>(_e342);
    let _e344 = lo_2;
    hi_2 = (_e344 + vec3(1u));
    levelBase = 0u;
    let _e349 = unnamed.frame[3u];
    if (_e349 != 0u) {
        let _e351 = lo_2;
        let _e352 = (*level_3);
        param_109 = _e352;
        let _e353 = ring_u0028_u1_u003b((&param_109));
        let _e355 = size_2;
        lo_2 = ((_e351 + _e353) % _e355);
        let _e357 = lo_2;
        let _e360 = lo_2;
        let _e363 = size_2;
        hi_2 = select((_e357 + vec3(1u)), vec3<u32>(0u, 0u, 0u), ((_e360 + vec3(1u)) == _e363));
        let _e366 = (*level_3);
        let _e367 = levelSize_u0028_();
        levelBase = (_e366 * _e367);
    }
    let _e370 = size_2[0u];
    let _e372 = size_2[0u];
    let _e374 = size_2[1u];
    pitch = vec3<u32>(1u, _e370, (_e372 * _e374));
    let _e377 = pitch;
    let _e378 = lo_2;
    lo_2 = (_e378 * _e377);
    let _e380 = pitch;
    let _e381 = hi_2;
    hi_2 = (_e381 * _e380);
    i_4 = 0u;
    loop {
        let _e383 = i_4;
        if (_e383 < 8u) {
            let _e385 = i_4;
            let _e388 = i_4;
            let _e393 = i_4;
            offset = vec3<i32>(bitcast<i32>((_e385 & 1u)), bitcast<i32>(((_e388 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e393 >> bitcast<u32>(2u))));
            let _e398 = base;
            let _e399 = offset;
            ijk = (_e398 + _e399);
            let _e401 = lo_2;
            let _e402 = hi_2;
            let _e403 = offset;
            coord = select(_e401, _e402, (_e403 != vec3<i32>(0i, 0i, 0i)));
            let _e406 = levelBase;
            let _e408 = coord[0u];
            let _e411 = coord[1u];
            let _e414 = coord[2u];
            slot_1 = (((_e406 + _e408) + _e411) + _e414);
            let _e416 = slot_1;
            probe_2 = min(_e416, ((bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u) - 1u));
            let _e424 = probe_2;
            start_3 = (_e424 * 321u);
            let _e426 = start_3;
            let _e430 = unnamed_1.atlas[(_e426 + 320u)];
            data = _e430;
            let _e432 = data[3u];
            if (_e432 <= 0f) {
                continue;
            }
            let _e434 = ijk;
            let _e436 = stepM;
            let _e439 = data;
            probeLocal = ((vec3<f32>(_e434) * _e436.xyz) + _e439.xyz);
            let _e442 = biased;
            let _e443 = probeLocal;
            delta_3 = (_e442 - _e443);
            let _e445 = delta_3;
            distanceToProbe = length(_e445);
            let _e447 = delta_3;
            let _e448 = distanceToProbe;
            dir = (_e447 / vec3(max(_e448, 0.0000001f)));
            let _e452 = dir;
            param_110 = _e452;
            param_111 = 14u;
            octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_110), (&param_111), (&param_112), (&param_113));
            let _e453 = param_112;
            visIds = _e453;
            let _e454 = param_113;
            visWeights = _e454;
            moments = vec2<f32>(0f, 0f);
            bounce = vec3<f32>(0f, 0f, 0f);
            j_4 = 0u;
            loop {
                let _e455 = j_4;
                if (_e455 < 4u) {
                    let _e457 = j_4;
                    let _e459 = visWeights[_e457];
                    let _e460 = start_3;
                    let _e462 = j_4;
                    let _e464 = visIds[_e462];
                    let _e468 = unnamed_1.atlas[((_e460 + 64u) + _e464)];
                    let _e472 = moments;
                    moments = (_e472 + ((_e468.xy * 2f) * _e459));
                    let _e474 = j_4;
                    let _e476 = lightWeights[_e474];
                    let _e477 = start_3;
                    let _e478 = j_4;
                    let _e480 = lightIds[_e478];
                    let _e484 = unnamed_1.atlas[(_e477 + _e480)];
                    let _e487 = bounce;
                    bounce = (_e487 + (_e484.xyz * _e476));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e489 = j_4;
                    j_4 = (_e489 + bitcast<u32>(1i));
                }
            }
            let _e493 = moments[1u];
            let _e495 = moments[0u];
            let _e497 = moments[0u];
            variance = abs((_e493 - (_e495 * _e497)));
            let _e501 = distanceToProbe;
            let _e503 = moments[0u];
            beyond = max(0f, (_e501 - _e503));
            let _e506 = beyond;
            if (_e506 == 0f) {
                local_12 = 1f;
            } else {
                let _e508 = variance;
                let _e509 = variance;
                let _e510 = beyond;
                let _e511 = beyond;
                local_12 = pow((_e508 / (_e509 + (_e510 * _e511))), 3f);
            }
            let _e516 = local_12;
            visibility_1 = _e516;
            let _e517 = f_2;
            let _e520 = f_2;
            let _e521 = offset;
            trilinear = max(vec3<f32>(0.001f, 0.001f, 0.001f), mix((vec3(1f) - _e517), _e520, vec3<f32>(_e521)));
            let _e525 = probeLocal;
            let _e526 = local_11;
            toProbe = (_e525 - _e526);
            let _e528 = toProbe;
            let _e529 = toProbe;
            let _e534 = (*n_8);
            wrap = (0.5f + (0.5f * dot((_e528 / vec3(max(length(_e529), 0.00000001f))), _e534)));
            let _e538 = wrap;
            let _e539 = wrap;
            let _e542 = visibility_1;
            w_1 = max(0.000001f, (((_e538 * _e539) + 0.2f) * max(0.05f, _e542)));
            let _e546 = w_1;
            if (_e546 < 0.2f) {
                let _e548 = w_1;
                let _e549 = w_1;
                let _e552 = w_1;
                w_1 = (_e552 * ((_e548 * _e549) * 25f));
            }
            let _e555 = trilinear[0u];
            let _e557 = trilinear[1u];
            let _e560 = trilinear[2u];
            let _e562 = w_1;
            w_1 = (_e562 * ((_e555 * _e557) * _e560));
            let _e564 = w_1;
            let _e565 = bounce;
            let _e569 = indirect;
            indirect = (_e569 + (pow(max(_e565, vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.5f, 2.5f, 2.5f)) * _e564));
            let _e571 = w_1;
            let _e572 = weightSum;
            weightSum = (_e572 + _e571);
            continue;
        } else {
            break;
        }
        continuing {
            let _e574 = i_4;
            i_4 = (_e574 + bitcast<u32>(1i));
        }
    }
    let _e577 = weightSum;
    if (_e577 <= 0f) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e579 = indirect;
    let _e580 = weightSum;
    mean = (_e579 / vec3(_e580));
    let _e583 = mean;
    let _e585 = mean;
    let _e586 = ((_e583 * 2f) * _e585);
    return vec4<f32>(_e586.x, _e586.y, _e586.z, 1f);
}

fn irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b(p_11: ptr<function, vec3<f32>>, n_9: ptr<function, vec3<f32>>, surfaceBias_1: ptr<function, vec3<f32>>) -> vec3<f32> {
    var nearLight: vec4<f32>;
    var edge_1: f32;
    var param_114: vec3<f32>;
    var param_115: vec3<f32>;
    var param_116: vec3<f32>;
    var param_117: u32;
    var param_118: f32;
    var farLight: vec4<f32>;
    var unused: f32;
    var param_119: vec3<f32>;
    var param_120: vec3<f32>;
    var param_121: vec3<f32>;
    var param_122: u32;
    var param_123: f32;
    var local_13: vec3<f32>;
    var phi_1154_: bool;

    let _e165 = (*p_11);
    param_114 = _e165;
    let _e166 = (*n_9);
    param_115 = _e166;
    let _e167 = (*surfaceBias_1);
    param_116 = _e167;
    param_117 = 0u;
    let _e168 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_114), (&param_115), (&param_116), (&param_117), (&param_118));
    let _e169 = param_118;
    edge_1 = _e169;
    nearLight = _e168;
    let _e172 = unnamed.frame[3u];
    let _e173 = (_e172 != 2u);
    phi_1154_ = _e173;
    if !(_e173) {
        let _e176 = nearLight[3u];
        let _e178 = edge_1;
        phi_1154_ = ((_e176 > 0f) && (_e178 >= 1f));
    }
    let _e182 = phi_1154_;
    if _e182 {
        let _e183 = nearLight;
        return _e183.xyz;
    }
    let _e185 = (*p_11);
    param_119 = _e185;
    let _e186 = (*n_9);
    param_120 = _e186;
    let _e187 = (*surfaceBias_1);
    param_121 = _e187;
    param_122 = 1u;
    let _e188 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_119), (&param_120), (&param_121), (&param_122), (&param_123));
    let _e189 = param_123;
    unused = _e189;
    farLight = _e188;
    let _e191 = farLight[3u];
    if (_e191 > 0f) {
        let _e193 = farLight;
        let _e195 = nearLight;
        let _e198 = nearLight[3u];
        let _e199 = edge_1;
        local_13 = mix(_e193.xyz, _e195.xyz, vec3((_e198 * _e199)));
    } else {
        let _e203 = nearLight;
        local_13 = _e203.xyz;
    }
    let _e205 = local_13;
    return _e205;
}

fn skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b(d_3: ptr<function, vec3<f32>>, t_3: ptr<function, f32>, limit_3: ptr<function, f32>) -> vec3<f32> {
    var local_14: vec3<f32>;
    var phi_439_: bool;

    let _e153 = unnamed.sky[3u];
    let _e154 = (_e153 > 0f);
    phi_439_ = _e154;
    if _e154 {
        let _e156 = (*d_3)[1u];
        phi_439_ = (_e156 > 0f);
    }
    let _e159 = phi_439_;
    let _e160 = (*t_3);
    let _e161 = (*limit_3);
    if (_e159 && (_e160 == _e161)) {
        let _e165 = unnamed.sky;
        local_14 = _e165.xyz;
    } else {
        local_14 = vec3<f32>(0f, 0f, 0f);
    }
    let _e167 = local_14;
    return _e167;
}

fn intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b(p_12: ptr<function, vec3<f32>>, d_4: ptr<function, vec3<f32>>, limit_4: ptr<function, f32>, epsilon_1: ptr<function, f32>, distance_1: ptr<function, f32>) -> i32 {
    var param_124: vec3<f32>;
    var param_125: vec3<f32>;
    var param_126: f32;
    var param_127: f32;
    var param_128: bool;
    var param_129: f32;

    let _e158 = (*p_12);
    param_124 = _e158;
    let _e159 = (*d_4);
    param_125 = _e159;
    let _e160 = (*limit_4);
    param_126 = _e160;
    let _e161 = (*epsilon_1);
    param_127 = _e161;
    param_128 = false;
    let _e162 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_124), (&param_125), (&param_126), (&param_127), (&param_128), (&param_129));
    let _e163 = param_129;
    (*distance_1) = _e163;
    return _e162;
}

fn guideBin_u0028_vf3_u003b(d_5: ptr<function, vec3<f32>>) -> u32 {
    var phi: f32;
    var local_15: f32;
    var phi_3273_: bool;

    let _e151 = (*d_5)[0u];
    let _e152 = (_e151 == 0f);
    phi_3273_ = _e152;
    if _e152 {
        let _e154 = (*d_5)[1u];
        phi_3273_ = (_e154 == 0f);
    }
    let _e157 = phi_3273_;
    if _e157 {
        local_15 = 0f;
    } else {
        let _e159 = (*d_5)[1u];
        let _e161 = (*d_5)[0u];
        local_15 = atan2(_e159, _e161);
    }
    let _e163 = local_15;
    phi = _e163;
    let _e164 = phi;
    let _e172 = (*d_5)[2u];
    return (min(7u, u32((8f * fract(((_e164 / 6.2831855f) + 1f))))) + (8u * min(7u, u32((4f * (clamp(_e172, -1f, 1f) + 1f))))));
}

fn direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b(index_1: ptr<function, u32>, fixedRay: ptr<function, bool>, count_2: ptr<function, u32>, salt: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var angle: f32;
    var d_6: vec3<f32>;
    var seed_1: u32;
    var param_130: u32;
    var param_131: u32;
    var u_6: f32;
    var param_132: u32;
    var a_3: f32;
    var param_133: u32;
    var b_2: f32;
    var param_134: u32;
    var q_5: vec4<f32>;

    let _e164 = (*index_1);
    let _e168 = (*count_2);
    z = (1f - (((2f * f32(_e164)) + 1f) / f32(_e168)));
    let _e172 = (*index_1);
    angle = (6.2831855f * fract((f32(_e172) * 0.618034f)));
    let _e177 = z;
    let _e178 = z;
    let _e183 = angle;
    let _e185 = angle;
    let _e188 = (vec2<f32>(cos(_e183), sin(_e185)) * sqrt(max(0f, (1f - (_e177 * _e178)))));
    let _e189 = z;
    d_6 = vec3<f32>(_e188.x, _e188.y, _e189);
    let _e193 = (*fixedRay);
    if _e193 {
        let _e194 = d_6;
        return _e194;
    }
    let _e197 = unnamed.frame[0u];
    let _e200 = unnamed.frame[2u];
    param_130 = _e200;
    let _e201 = hash_u0028_u1_u003b((&param_130));
    let _e203 = (*salt);
    param_131 = ((_e197 ^ _e201) ^ _e203);
    let _e205 = hash_u0028_u1_u003b((&param_131));
    seed_1 = _e205;
    let _e206 = seed_1;
    param_132 = _e206;
    let _e207 = rand_u0028_u1_u003b((&param_132));
    u_6 = _e207;
    let _e208 = seed_1;
    param_133 = (_e208 + 1u);
    let _e210 = rand_u0028_u1_u003b((&param_133));
    a_3 = (6.2831855f * _e210);
    let _e212 = seed_1;
    param_134 = (_e212 + 2u);
    let _e214 = rand_u0028_u1_u003b((&param_134));
    b_2 = (6.2831855f * _e214);
    let _e216 = u_6;
    let _e219 = a_3;
    let _e221 = a_3;
    let _e224 = (vec2<f32>(sin(_e219), cos(_e221)) * sqrt((1f - _e216)));
    let _e225 = u_6;
    let _e227 = b_2;
    let _e229 = b_2;
    let _e232 = (vec2<f32>(sin(_e227), cos(_e229)) * sqrt(_e225));
    q_5 = vec4<f32>(_e224.x, _e224.y, _e232.x, _e232.y);
    let _e238 = d_6;
    let _e239 = q_5;
    let _e241 = q_5;
    let _e243 = d_6;
    let _e246 = q_5[3u];
    let _e247 = d_6;
    return normalize((_e238 + (cross(_e239.xyz, (cross(_e241.xyz, _e243) - (_e247 * _e246))) * 2f)));
}

fn sampleDirection_u0028_u1_u003b_u1_u003b_f1_u003b(index_2: ptr<function, u32>, probe_3: ptr<function, u32>, weight_3: ptr<function, f32>) -> vec3<f32> {
    var sum_2: f32;
    var batch: u32;
    var salt_1: u32;
    var param_135: f32;
    var param_136: u32;
    var param_137: bool;
    var param_138: u32;
    var param_139: u32;
    var d_7: vec3<f32>;
    var param_140: u32;
    var param_141: bool;
    var param_142: u32;
    var param_143: u32;
    var bin_2: u32;
    var param_144: vec3<f32>;
    var j_5: u32;
    var ordinal: u32;
    var k: u32;
    var key: u32;
    var param_145: u32;
    var param_146: u32;
    var param_147: u32;
    var param_148: u32;
    var cell_2: u32;
    var param_149: u32;
    var param_150: u32;
    var col: u32;
    var row_1: u32;
    var jitter: u32;
    var param_151: u32;
    var phi_1: f32;
    var param_152: u32;
    var z_1: f32;
    var param_153: u32;
    var phi_3514_: bool;

    (*weight_3) = 1f;
    let _e185 = cdf[63i];
    sum_2 = _e185;
    let _e186 = (*index_2);
    batch = (_e186 / 56u);
    let _e188 = batch;
    salt_1 = (_e188 * 277803737u);
    let _e190 = (*index_2);
    (*index_2) = (_e190 % 56u);
    let _e192 = sum_2;
    let _e194 = !((_e192 > 0f));
    phi_3514_ = _e194;
    if !(_e194) {
        let _e196 = sum_2;
        param_135 = _e196;
        let _e197 = infiniteBits_u0028_f1_u003b((&param_135));
        phi_3514_ = _e197;
    }
    let _e199 = phi_3514_;
    if _e199 {
        let _e200 = (*index_2);
        param_136 = _e200;
        param_137 = false;
        param_138 = 56u;
        let _e201 = salt_1;
        param_139 = _e201;
        let _e202 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_136), (&param_137), (&param_138), (&param_139));
        return _e202;
    }
    let _e203 = (*index_2);
    if (_e203 < 32u) {
        let _e205 = (*index_2);
        param_140 = _e205;
        param_141 = false;
        param_142 = 32u;
        let _e206 = salt_1;
        param_143 = _e206;
        let _e207 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_140), (&param_141), (&param_142), (&param_143));
        d_7 = _e207;
        let _e208 = d_7;
        param_144 = _e208;
        let _e209 = guideBin_u0028_vf3_u003b((&param_144));
        bin_2 = _e209;
    } else {
        let _e210 = batch;
        let _e212 = (*index_2);
        j_5 = (((_e210 * 24u) + _e212) - 32u);
        let _e215 = j_5;
        let _e217 = chosen[_e215];
        bin_2 = min(_e217, 63u);
        let _e219 = (*probe_3);
        let _e220 = bin_2;
        let _e222 = bin_2;
        let _e229 = unnamed_3.probes[_e219].ordinal[(_e220 / 4u)][(_e222 % 4u)];
        ordinal = u32(_e229);
        let _e231 = batch;
        k = (_e231 * 24u);
        loop {
            let _e233 = k;
            let _e234 = j_5;
            if (_e233 < _e234) {
                let _e236 = k;
                let _e238 = chosen[_e236];
                let _e239 = bin_2;
                let _e242 = ordinal;
                ordinal = (_e242 + select(0u, 1u, (_e238 == _e239)));
                continue;
            } else {
                break;
            }
            continuing {
                let _e244 = k;
                k = (_e244 + bitcast<u32>(1i));
            }
        }
        let _e247 = (*probe_3);
        param_145 = _e247;
        let _e248 = hash_u0028_u1_u003b((&param_145));
        let _e249 = bin_2;
        param_146 = (_e249 + 64u);
        let _e251 = hash_u0028_u1_u003b((&param_146));
        let _e253 = salt_1;
        let _e257 = unnamed.frame[2u];
        param_147 = (_e257 + 127u);
        let _e259 = hash_u0028_u1_u003b((&param_147));
        param_148 = (((_e248 ^ _e251) ^ _e253) ^ _e259);
        let _e261 = hash_u0028_u1_u003b((&param_148));
        key = _e261;
        let _e262 = ordinal;
        let _e263 = key;
        let _e264 = ordinal;
        param_149 = (_e264 >> bitcast<u32>(4u));
        let _e267 = hash_u0028_u1_u003b((&param_149));
        param_150 = (_e263 ^ _e267);
        let _e269 = hash_u0028_u1_u003b((&param_150));
        cell_2 = ((_e262 ^ _e269) & 15u);
        let _e272 = cell_2;
        let _e276 = cell_2;
        col = (((_e272 & 1u) << bitcast<u32>(1u)) | ((_e276 >> bitcast<u32>(2u)) & 1u));
        let _e281 = cell_2;
        let _e283 = cell_2;
        row_1 = ((_e281 & 2u) | ((_e283 >> bitcast<u32>(3u)) & 1u));
        let _e288 = key;
        let _e289 = ordinal;
        param_151 = ((_e288 + (2u * _e289)) + 1u);
        let _e293 = hash_u0028_u1_u003b((&param_151));
        jitter = _e293;
        let _e294 = bin_2;
        let _e297 = col;
        let _e299 = jitter;
        param_152 = _e299;
        let _e300 = rand_u0028_u1_u003b((&param_152));
        phi_1 = ((f32((_e294 % 8u)) + ((f32(_e297) + _e300) * 0.25f)) * 0.7853982f);
        let _e305 = bin_2;
        let _e308 = row_1;
        let _e310 = jitter;
        param_153 = (_e310 + 1u);
        let _e312 = rand_u0028_u1_u003b((&param_153));
        z_1 = (((f32((_e305 / 8u)) + ((f32(_e308) + _e312) * 0.25f)) * 0.25f) - 1f);
        let _e318 = z_1;
        let _e319 = z_1;
        let _e324 = phi_1;
        let _e326 = phi_1;
        let _e329 = (vec2<f32>(cos(_e324), sin(_e326)) * sqrt(max(0f, (1f - (_e318 * _e319)))));
        let _e330 = z_1;
        d_7 = vec3<f32>(_e329.x, _e329.y, _e330);
    }
    let _e334 = bin_2;
    let _e336 = guideMass[_e334];
    let _e338 = sum_2;
    (*weight_3) = (56f / (32f + ((1536f * _e336) / _e338)));
    let _e342 = d_7;
    return _e342;
}

fn gridPosition_u0028_u1_u003b(slot_2: ptr<function, u32>) -> vec3<f32> {
    var level_4: u32;
    var s_2: vec3<u32>;
    var p_13: vec3<u32>;
    var param_154: u32;
    var param_155: u32;
    var param_156: u32;

    let _e154 = (*slot_2);
    let _e155 = levelSize_u0028_();
    level_4 = (_e154 / _e155);
    let _e157 = gridSize_u0028_();
    s_2 = _e157;
    let _e158 = (*slot_2);
    let _e160 = s_2[0u];
    let _e162 = (*slot_2);
    let _e164 = s_2[0u];
    let _e167 = s_2[1u];
    let _e169 = (*slot_2);
    let _e171 = s_2[0u];
    let _e173 = s_2[1u];
    let _e177 = s_2[2u];
    p_13 = vec3<u32>((_e158 % _e160), ((_e162 / _e164) % _e167), ((_e169 / (_e171 * _e173)) % _e177));
    let _e180 = level_4;
    param_154 = _e180;
    let _e181 = levelOrigin_u0028_u1_u003b((&param_154));
    let _e183 = level_4;
    param_155 = _e183;
    let _e184 = levelStep_u0028_u1_u003b((&param_155));
    let _e186 = p_13;
    let _e187 = s_2;
    let _e189 = level_4;
    param_156 = _e189;
    let _e190 = ring_u0028_u1_u003b((&param_156));
    let _e192 = s_2;
    return (_e181.xyz + (_e184.xyz * vec3<f32>((((_e186 + _e187) - _e190) % _e192))));
}

fn traceSample_u0028_u1_u003b(rayIndex: ptr<function, u32>) {
    var lane_1: u32;
    var probe_4: u32;
    var id_1: u32;
    var fixedRay_1: bool;
    var slots: u32;
    var at: u32;
    var local_16: u32;
    var solidAngleWeight: f32;
    var level_5: u32;
    var stepM_1: vec4<f32>;
    var param_157: u32;
    var pos: vec3<f32>;
    var param_158: u32;
    var data_1: vec4<f32>;
    var d_8: vec3<f32>;
    var param_159: u32;
    var param_160: bool;
    var param_161: u32;
    var param_162: u32;
    var param_163: u32;
    var param_164: u32;
    var param_165: f32;
    var param_166: vec3<f32>;
    var param_167: vec3<f32>;
    var param_168: f32;
    var param_169: u32;
    var param_170: u32;
    var t_4: f32;
    var tri: i32;
    var param_171: u32;
    var distance_2: f32;
    var param_172: vec3<f32>;
    var param_173: vec3<f32>;
    var param_174: f32;
    var param_175: f32;
    var param_176: f32;
    var i_5: u32;
    var t_5: f32;
    var param_177: Panel;
    var param_178: vec3<f32>;
    var param_179: vec3<f32>;
    var param_180: f32;
    var t_6: f32;
    var indirect_1: vec3<f32>;
    var param_181: vec3<f32>;
    var param_182: f32;
    var param_183: f32;
    var base_1: u32;
    var n_10: vec3<f32>;
    var roughnessTag_4: f32;
    var material_4: vec4<f32>;
    var metal_1: f32;
    var local_17: f32;
    var diffuse: vec3<f32>;
    var hit: vec3<f32>;
    var back: bool;
    var bounce_1: vec3<f32>;
    var local_18: vec3<f32>;
    var param_184: vec3<f32>;
    var param_185: vec3<f32>;
    var param_186: vec3<f32>;
    var param_187: vec3<f32>;
    var param_188: vec3<f32>;
    var param_189: vec3<f32>;
    var param_190: vec4<f32>;
    var param_191: f32;
    var i_6: u32;
    var seed_2: u32;
    var param_192: u32;
    var param_193: u32;
    var param_194: u32;
    var param_195: u32;
    var param_196: u32;
    var param_197: u32;
    var param_198: vec3<f32>;
    var param_199: vec3<f32>;
    var param_200: vec3<f32>;
    var param_201: vec4<f32>;
    var param_202: f32;
    var param_203: vec2<f32>;
    var phi_4104_: bool;
    var phi_4140_: bool;
    var phi_4148_: bool;
    var phi_4159_: bool;
    var phi_4167_: bool;
    var phi_4175_: bool;
    var phi_4195_: bool;
    var phi_4197_: bool;
    var phi_4215_: bool;
    var phi_4329_: bool;
    var phi_4348_: bool;
    var phi_4440_: bool;

    sdfUnknown = false;
    let _e229 = gl_WorkGroupID_1[0u];
    lane_1 = _e229;
    let _e230 = lane_1;
    probe_4 = _e230;
    let _e231 = lane_1;
    let _e233 = (*rayIndex);
    id_1 = ((_e231 * 160u) + _e233);
    let _e235 = (*rayIndex);
    fixedRay_1 = (_e235 < 32u);
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u);
    let _e242 = slots;
    let _e243 = probe_4;
    at = (_e242 + _e243);
    let _e245 = at;
    if (_e245 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        let _e251 = at;
        let _e254 = unnamed.plan[_e251];
        let _e255 = slots;
        local_16 = min(_e254, (_e255 - 1u));
    } else {
        local_16 = 0u;
    }
    let _e258 = local_16;
    probe_4 = _e258;
    solidAngleWeight = 1f;
    let _e259 = probe_4;
    let _e260 = levelSize_u0028_();
    level_5 = (_e259 / _e260);
    let _e262 = level_5;
    param_157 = _e262;
    let _e263 = levelStep_u0028_u1_u003b((&param_157));
    stepM_1 = _e263;
    let _e264 = probe_4;
    param_158 = _e264;
    let _e265 = gridPosition_u0028_u1_u003b((&param_158));
    pos = _e265;
    let _e266 = probe_4;
    let _e271 = unnamed_1.atlas[((_e266 * 321u) + 320u)];
    data_1 = _e271;
    let _e272 = fixedRay_1;
    let _e273 = !(_e272);
    phi_4104_ = _e273;
    if _e273 {
        let _e275 = data_1[3u];
        phi_4104_ = (_e275 < 0f);
    }
    let _e278 = phi_4104_;
    if _e278 {
        return;
    }
    let _e279 = data_1;
    let _e281 = pos;
    pos = (_e281 + _e279.xyz);
    let _e283 = fixedRay_1;
    if _e283 {
        let _e284 = (*rayIndex);
        param_159 = _e284;
        param_160 = true;
        param_161 = 32u;
        param_162 = 0u;
        let _e285 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_159), (&param_160), (&param_161), (&param_162));
        d_8 = _e285;
    } else {
        let _e286 = (*rayIndex);
        param_163 = (_e286 - 32u);
        let _e288 = probe_4;
        param_164 = _e288;
        let _e289 = sampleDirection_u0028_u1_u003b_u1_u003b_f1_u003b((&param_163), (&param_164), (&param_165));
        let _e290 = param_165;
        solidAngleWeight = _e290;
        d_8 = _e289;
    }
    let _e291 = validGrid_u0028_();
    let _e292 = !(_e291);
    phi_4140_ = _e292;
    if !(_e292) {
        let _e294 = pos;
        param_166 = _e294;
        let _e295 = nanBits_u0028_vf3_u003b((&param_166));
        phi_4140_ = any(_e295);
    }
    let _e298 = phi_4140_;
    phi_4148_ = _e298;
    if !(_e298) {
        let _e300 = pos;
        param_167 = _e300;
        let _e301 = infiniteBits_u0028_vf3_u003b((&param_167));
        phi_4148_ = any(_e301);
    }
    let _e304 = phi_4148_;
    phi_4159_ = _e304;
    if !(_e304) {
        let _e306 = d_8;
        let _e307 = d_8;
        phi_4159_ = !((abs((dot(_e306, _e307) - 1f)) < 0.001f));
    }
    let _e314 = phi_4159_;
    phi_4167_ = _e314;
    if !(_e314) {
        let _e317 = stepM_1[3u];
        phi_4167_ = !((_e317 > 0f));
    }
    let _e321 = phi_4167_;
    phi_4175_ = _e321;
    if !(_e321) {
        let _e324 = stepM_1[3u];
        param_168 = _e324;
        let _e325 = infiniteBits_u0028_f1_u003b((&param_168));
        phi_4175_ = _e325;
    }
    let _e327 = phi_4175_;
    phi_4197_ = _e327;
    if !(_e327) {
        let _e329 = level_5;
        param_169 = _e329;
        let _e330 = levelOrigin_u0028_u1_u003b((&param_169));
        let _e333 = ((_e330.w * 0.004f) >= 0f);
        phi_4195_ = _e333;
        if _e333 {
            let _e334 = level_5;
            param_170 = _e334;
            let _e335 = levelOrigin_u0028_u1_u003b((&param_170));
            let _e339 = stepM_1[3u];
            phi_4195_ = ((_e335.w * 0.004f) < _e339);
        }
        let _e342 = phi_4195_;
        phi_4197_ = !(_e342);
    }
    let _e345 = phi_4197_;
    if _e345 {
        let _e346 = id_1;
        unnamed_4.rays[_e346].directionDistance = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).directionDistance;
        unnamed_4.rays[_e346].indirect = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).indirect;
        return;
    }
    let _e353 = fixedRay_1;
    phi_4215_ = _e353;
    if _e353 {
        let _e354 = atomicLoad((&retrace));
        phi_4215_ = (_e354 == 0u);
    }
    let _e357 = phi_4215_;
    if _e357 {
        let _e358 = probe_4;
        let _e359 = (*rayIndex);
        let _e367 = unnamed_3.probes[_e358].history[((6u * _e359) + 1u)][3u];
        t_4 = _e367;
        let _e368 = id_1;
        let _e369 = d_8;
        let _e370 = t_4;
        let _e375 = (*rayIndex);
        let _e377 = fixedKey[_e375];
        let _e379 = Ray(vec4<f32>(_e369.x, _e369.y, _e369.z, _e370), vec4<f32>(_e377, 0f, 0f, 0f));
        unnamed_4.rays[_e368].directionDistance = _e379.directionDistance;
        unnamed_4.rays[_e368].indirect = _e379.indirect;
        return;
    }
    let _e386 = level_5;
    param_171 = _e386;
    let _e387 = levelOrigin_u0028_u1_u003b((&param_171));
    let _e390 = pos;
    param_172 = _e390;
    let _e391 = d_8;
    param_173 = _e391;
    let _e393 = stepM_1[3u];
    param_174 = _e393;
    param_175 = (_e387.w * 0.004f);
    let _e394 = intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b((&param_172), (&param_173), (&param_174), (&param_175), (&param_176));
    let _e395 = param_176;
    distance_2 = _e395;
    tri = _e394;
    i_5 = 0u;
    loop {
        let _e396 = i_5;
        let _e397 = panelCount_u0028_();
        if (_e396 < _e397) {
            let _e399 = i_5;
            let _e402 = unnamed.panels[_e399];
            param_177.center = _e402.center;
            param_177.u = _e402.u;
            param_177.v = _e402.v;
            param_177.radiance = _e402.radiance;
            let _e411 = pos;
            param_178 = _e411;
            let _e412 = d_8;
            param_179 = _e412;
            let _e413 = distance_2;
            param_180 = _e413;
            let _e414 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_177), (&param_178), (&param_179), (&param_180));
            t_5 = _e414;
            let _e415 = t_5;
            let _e416 = distance_2;
            if (_e415 < _e416) {
                let _e418 = t_5;
                distance_2 = _e418;
                tri = -1i;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e419 = i_5;
            i_5 = (_e419 + bitcast<u32>(1i));
        }
    }
    let _e422 = sdfUnknown;
    if _e422 {
        let _e423 = id_1;
        let _e424 = d_8;
        let _e429 = fixedRay_1;
        let _e432 = Ray(vec4<f32>(_e424.x, _e424.y, _e424.z, 0f), vec4<f32>(0f, 0f, 0f, select(0f, -1f, _e429)));
        unnamed_4.rays[_e423].directionDistance = _e432.directionDistance;
        unnamed_4.rays[_e423].indirect = _e432.indirect;
        return;
    }
    let _e439 = fixedRay_1;
    if _e439 {
        let _e440 = tri;
        let _e441 = (_e440 < 0i);
        phi_4329_ = _e441;
        if _e441 {
            let _e442 = distance_2;
            let _e444 = stepM_1[3u];
            phi_4329_ = (_e442 == _e444);
        }
        let _e447 = phi_4329_;
        let _e448 = distance_2;
        t_6 = select(_e448, 1000000000000000000000000000f, _e447);
        let _e450 = tri;
        let _e451 = (_e450 >= 0i);
        phi_4348_ = _e451;
        if _e451 {
            let _e452 = sdfNormal;
            let _e453 = tri;
            let _e458 = unnamed_2.scene[(2u * bitcast<u32>(_e453))];
            let _e461 = d_8;
            phi_4348_ = (dot((_e452 * _e458.xyz), _e461) > 0f);
        }
        let _e465 = phi_4348_;
        if _e465 {
            let _e466 = t_6;
            t_6 = (_e466 * -0.2f);
        }
        let _e468 = id_1;
        let _e469 = d_8;
        let _e470 = t_6;
        let _e475 = (*rayIndex);
        let _e477 = fixedKey[_e475];
        let _e479 = Ray(vec4<f32>(_e469.x, _e469.y, _e469.z, _e470), vec4<f32>(_e477, 0f, 0f, 0f));
        unnamed_4.rays[_e468].directionDistance = _e479.directionDistance;
        unnamed_4.rays[_e468].indirect = _e479.indirect;
        return;
    }
    let _e486 = d_8;
    param_181 = _e486;
    let _e487 = distance_2;
    param_182 = _e487;
    let _e489 = stepM_1[3u];
    param_183 = _e489;
    let _e490 = skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b((&param_181), (&param_182), (&param_183));
    indirect_1 = _e490;
    let _e491 = tri;
    if (_e491 >= 0i) {
        let _e493 = tri;
        base_1 = (2u * bitcast<u32>(_e493));
        let _e496 = base_1;
        let _e499 = unnamed_2.scene[_e496];
        n_10 = _e499.xyz;
        let _e501 = sdfNormal;
        let _e502 = n_10;
        n_10 = (_e501 * _e502);
        let _e504 = base_1;
        let _e508 = unnamed_2.scene[_e504][3u];
        roughnessTag_4 = _e508;
        let _e509 = base_1;
        let _e513 = unnamed_2.scene[(_e509 + 1u)];
        material_4 = _e513;
        let _e514 = roughnessTag_4;
        if (_e514 >= 1f) {
            let _e517 = material_4[3u];
            local_17 = clamp(_e517, 0f, 1f);
        } else {
            local_17 = 0f;
        }
        let _e519 = local_17;
        metal_1 = _e519;
        let _e520 = material_4;
        let _e522 = metal_1;
        diffuse = (_e520.xyz * (1f - _e522));
        let _e525 = pos;
        let _e526 = d_8;
        let _e527 = distance_2;
        hit = (_e525 + (_e526 * _e527));
        let _e530 = n_10;
        let _e531 = d_8;
        back = (dot(_e530, _e531) > 0f);
        let _e534 = back;
        phi_4440_ = _e534;
        if _e534 {
            let _e535 = distance_2;
            phi_4440_ = ((_e535 * -0.2f) < 0f);
        }
        let _e539 = phi_4440_;
        if _e539 {
            let _e540 = id_1;
            let _e541 = d_8;
            let _e542 = distance_2;
            let _e548 = solidAngleWeight;
            let _e550 = Ray(vec4<f32>(_e541.x, _e541.y, _e541.z, (_e542 * -0.2f)), vec4<f32>(0f, 0f, 0f, _e548));
            unnamed_4.rays[_e540].directionDistance = _e550.directionDistance;
            unnamed_4.rays[_e540].indirect = _e550.indirect;
            return;
        }
        let _e557 = back;
        if _e557 {
            let _e558 = n_10;
            n_10 = -(_e558);
        }
        let _e562 = unnamed.frame[0u];
        if (_e562 == 0u) {
            local_18 = vec3<f32>(0f, 0f, 0f);
        } else {
            let _e564 = n_10;
            let _e565 = d_8;
            let _e567 = hit;
            param_184 = _e567;
            let _e568 = n_10;
            param_185 = _e568;
            param_186 = (_e564 - _e565);
            let _e569 = irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_184), (&param_185), (&param_186));
            local_18 = _e569;
        }
        let _e570 = local_18;
        bounce_1 = _e570;
        let _e571 = diffuse;
        let _e572 = hitAmbient_u0028_();
        let _e573 = bounce_1;
        indirect_1 = (_e571 * (_e572 + _e573));
        let _e576 = n_10;
        let _e577 = n_10;
        if (abs((dot(_e576, _e577) - 1f)) < 0.001f) {
            let _e582 = d_8;
            let _e584 = hit;
            param_187 = _e584;
            let _e585 = n_10;
            param_188 = _e585;
            param_189 = -(_e582);
            let _e586 = material_4;
            param_190 = _e586;
            let _e587 = roughnessTag_4;
            param_191 = _e587;
            let _e588 = analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_187), (&param_188), (&param_189), (&param_190), (&param_191));
            let _e589 = indirect_1;
            indirect_1 = (_e589 + _e588);
            i_6 = 0u;
            loop {
                let _e591 = i_6;
                let _e592 = panelCount_u0028_();
                if (_e591 < _e592) {
                    let _e594 = i_6;
                    let _e598 = unnamed.panels[_e594].radiance;
                    if !(any((_e598.xyz > vec3<f32>(0f, 0f, 0f)))) {
                        continue;
                    }
                    let _e603 = probe_4;
                    let _e605 = (*rayIndex);
                    let _e609 = unnamed.frame[0u];
                    let _e614 = unnamed.frame[2u];
                    param_192 = _e614;
                    let _e615 = hash_u0028_u1_u003b((&param_192));
                    let _e617 = i_6;
                    param_193 = _e617;
                    let _e618 = hash_u0028_u1_u003b((&param_193));
                    param_194 = (((((_e603 * 256u) + _e605) + (_e609 * 32768u)) ^ _e615) ^ _e618);
                    let _e620 = hash_u0028_u1_u003b((&param_194));
                    seed_2 = _e620;
                    let _e621 = i_6;
                    let _e625 = unnamed.panels[_e621].radiance;
                    let _e627 = d_8;
                    let _e629 = seed_2;
                    param_195 = _e629;
                    let _e630 = rand_u0028_u1_u003b((&param_195));
                    let _e631 = seed_2;
                    param_196 = (_e631 + 1u);
                    let _e633 = rand_u0028_u1_u003b((&param_196));
                    let _e635 = i_6;
                    param_197 = _e635;
                    let _e636 = hit;
                    param_198 = _e636;
                    let _e637 = n_10;
                    param_199 = _e637;
                    param_200 = -(_e627);
                    let _e638 = material_4;
                    param_201 = _e638;
                    let _e639 = roughnessTag_4;
                    param_202 = _e639;
                    param_203 = vec2<f32>(_e630, _e633);
                    let _e640 = hitPanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b_vf2_u003b((&param_197), (&param_198), (&param_199), (&param_200), (&param_201), (&param_202), (&param_203));
                    let _e642 = indirect_1;
                    indirect_1 = (_e642 + (_e625.xyz * _e640));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e644 = i_6;
                    i_6 = (_e644 + bitcast<u32>(1i));
                }
            }
        }
        let _e647 = back;
        if _e647 {
            let _e648 = distance_2;
            distance_2 = (_e648 * -0.2f);
        }
    }
    let _e650 = sdfUnknown;
    if _e650 {
        let _e651 = solidAngleWeight;
        solidAngleWeight = -(_e651);
    }
    let _e653 = id_1;
    let _e654 = d_8;
    let _e655 = distance_2;
    let _e660 = indirect_1;
    let _e661 = solidAngleWeight;
    let _e666 = Ray(vec4<f32>(_e654.x, _e654.y, _e654.z, _e655), vec4<f32>(_e660.x, _e660.y, _e660.z, _e661));
    unnamed_4.rays[_e653].directionDistance = _e666.directionDistance;
    unnamed_4.rays[_e653].indirect = _e666.indirect;
    return;
}

fn checkClassification_u0028_u1_u003b(p_14: ptr<function, u32>) {
    var j_6: u32;
    var size_3: u32;
    var count_3: u32;
    var local_19: u32;
    var valid: bool;
    var value: f32;
    var row_2: u32;
    var pos_1: vec3<f32>;
    var param_204: u32;
    var param_205: u32;
    var param_206: u32;
    var phi_3925_: bool;
    var phi_3930_: bool;
    var phi_3940_: bool;
    var phi_4035_: bool;

    let _e159 = gl_LocalInvocationIndex_1;
    j_6 = _e159;
    let _e160 = j_6;
    if (_e160 == 0u) {
        atomicStore((&retrace), 0u);
    }
    workgroupBarrier();
    let _e162 = j_6;
    if (_e162 < 32u) {
        size_3 = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.scene))));
        let _e168 = size_3;
        if (_e168 == 0u) {
            local_19 = 0u;
        } else {
            let _e170 = size_3;
            let _e175 = unnamed_2.scene[(_e170 - 1u)][0u];
            local_19 = bitcast<u32>(_e175);
        }
        let _e177 = local_19;
        count_3 = _e177;
        let _e178 = count_3;
        let _e180 = count_3;
        let _e182 = ((_e178 >= 1u) && (_e180 <= 2u));
        phi_3925_ = _e182;
        if _e182 {
            let _e183 = size_3;
            let _e184 = count_3;
            phi_3925_ = (_e183 > (4u * _e184));
        }
        let _e188 = phi_3925_;
        phi_3930_ = _e188;
        if _e188 {
            let _e189 = panelCount_u0028_();
            phi_3930_ = (_e189 == 0u);
        }
        let _e192 = phi_3930_;
        valid = _e192;
        value = 0f;
        let _e193 = valid;
        phi_3940_ = _e193;
        if _e193 {
            let _e194 = j_6;
            let _e195 = count_3;
            phi_3940_ = (_e194 < (12u * _e195));
        }
        let _e199 = phi_3940_;
        if _e199 {
            let _e200 = size_3;
            let _e201 = count_3;
            let _e204 = j_6;
            let _e208 = j_6;
            row_2 = (((_e200 - (4u * _e201)) + (4u * (_e204 / 12u))) + ((_e208 % 12u) / 4u));
            let _e212 = row_2;
            let _e213 = j_6;
            let _e218 = unnamed_2.scene[_e212][(_e213 % 4u)];
            value = _e218;
        } else {
            let _e219 = j_6;
            let _e221 = j_6;
            if ((_e219 >= 24u) && (_e221 < 28u)) {
                let _e224 = (*p_14);
                param_204 = _e224;
                let _e225 = gridPosition_u0028_u1_u003b((&param_204));
                let _e226 = (*p_14);
                let _e231 = unnamed_1.atlas[((_e226 * 321u) + 320u)];
                pos_1 = (_e225 + _e231.xyz);
                let _e234 = pos_1;
                let _e235 = (*p_14);
                let _e236 = levelSize_u0028_();
                param_205 = (_e235 / _e236);
                let _e238 = levelStep_u0028_u1_u003b((&param_205));
                let _e243 = vec4<f32>(_e234.x, _e234.y, _e234.z, _e238.w);
                let _e244 = j_6;
                let _e245 = (_e244 - 24u);
                value = select(select(select(_e243[0u], _e243[1u], (1u == _e245)), _e243[2u], (2u == _e245)), _e243[3u], (3u == _e245));
            } else {
                let _e260 = j_6;
                if (_e260 == 29u) {
                    let _e262 = (*p_14);
                    let _e263 = levelSize_u0028_();
                    param_206 = (_e262 / _e263);
                    let _e265 = levelOrigin_u0028_u1_u003b((&param_206));
                    value = _e265.w;
                } else {
                    let _e267 = j_6;
                    let _e269 = valid;
                    if ((_e267 == 28u) && _e269) {
                        let _e271 = count_3;
                        value = f32(_e271);
                    }
                }
            }
        }
        let _e273 = j_6;
        let _e274 = value;
        fixedKey[_e273] = _e274;
        let _e276 = valid;
        let _e277 = !(_e276);
        phi_4035_ = _e277;
        if !(_e277) {
            let _e279 = (*p_14);
            let _e280 = j_6;
            let _e288 = unnamed_3.probes[_e279].history[((6u * _e280) + 2u)][3u];
            let _e289 = value;
            phi_4035_ = (_e288 != _e289);
        }
        let _e292 = phi_4035_;
        if _e292 {
            let _e293 = atomicOr((&retrace), 1u);
        }
    }
    workgroupBarrier();
    return;
}

fn reuseGeometry_u0028_u1_u003b(p_15: ptr<function, u32>) -> bool {
    let _e148 = (*p_15);
    let _e153 = unnamed_3.probes[_e148].schedule[0u];
    return (_e153 < -1f);
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var slots_1: u32;
    var lane_2: u32;
    var p_16: u32;
    var param_207: u32;
    var param_208: u32;
    var param_209: u32;
    var param_210: u32;
    var param_211: u32;
    var start_4: u32;
    var param_212: u32;
    var count_4: u32;
    var param_213: u32;
    var i_7: u32;
    var param_214: u32;
    var phi_4646_: bool;
    var phi_4670_: bool;

    sdfUnknown = false;
    slots_1 = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u);
    let _e167 = gl_WorkGroupIDArg[0u];
    lane_2 = _e167;
    let _e168 = slots_1;
    let _e169 = lane_2;
    if ((_e168 + _e169) >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        return;
    }
    let _e176 = slots_1;
    let _e177 = lane_2;
    let _e181 = unnamed.plan[(_e176 + _e177)];
    p_16 = _e181;
    let _e182 = p_16;
    let _e183 = slots_1;
    let _e184 = (_e182 >= _e183);
    phi_4646_ = _e184;
    if !(_e184) {
        let _e186 = p_16;
        phi_4646_ = (_e186 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.probes)))));
    }
    let _e193 = phi_4646_;
    if _e193 {
        return;
    }
    let _e194 = p_16;
    let _e199 = unnamed_3.probes[_e194].schedule[0u];
    if (_e199 == -1f) {
        return;
    }
    let _e201 = p_16;
    param_207 = _e201;
    let _e202 = reuseGeometry_u0028_u1_u003b((&param_207));
    let _e203 = !(_e202);
    phi_4670_ = _e203;
    if !(_e203) {
        let _e205 = p_16;
        let _e211 = unnamed_1.atlas[((_e205 * 321u) + 320u)][3u];
        phi_4670_ = (_e211 < 0f);
    }
    let _e214 = phi_4670_;
    if _e214 {
        let _e215 = p_16;
        param_208 = _e215;
        checkClassification_u0028_u1_u003b((&param_208));
    }
    let _e216 = p_16;
    let _e222 = unnamed_1.atlas[((_e216 * 321u) + 320u)][3u];
    if (_e222 < 0f) {
        let _e225 = gl_LocalInvocationID_1[0u];
        if (_e225 < 32u) {
            let _e228 = gl_LocalInvocationID_1[0u];
            param_209 = _e228;
            traceSample_u0028_u1_u003b((&param_209));
        }
        return;
    }
    let _e229 = p_16;
    param_210 = _e229;
    prepareGuide_u0028_u1_u003b((&param_210));
    let _e230 = p_16;
    param_211 = _e230;
    prepareSequence_u0028_u1_u003b((&param_211));
    let _e231 = p_16;
    param_212 = _e231;
    let _e232 = reuseGeometry_u0028_u1_u003b((&param_212));
    start_4 = select(0u, 32u, _e232);
    let _e234 = p_16;
    param_213 = _e234;
    let _e235 = lightingCount_u0028_u1_u003b((&param_213));
    count_4 = (32u + _e235);
    let _e237 = start_4;
    let _e239 = gl_LocalInvocationID_1[0u];
    i_7 = (_e237 + _e239);
    loop {
        let _e241 = i_7;
        let _e242 = count_4;
        if (_e241 < _e242) {
            let _e244 = i_7;
            param_214 = _e244;
            traceSample_u0028_u1_u003b((&param_214));
            continue;
        } else {
            break;
        }
        continuing {
            let _e245 = i_7;
            i_7 = (_e245 + 128u);
        }
    }
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_index) gl_LocalInvocationIndex: u32) {
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    main_1(gl_WorkGroupID);
}
