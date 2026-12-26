struct Panel {
    center: vec4<f32>,
    u: vec4<f32>,
    v: vec4<f32>,
    radiance: vec4<f32>,
}

struct Clearance {
    valid: bool,
    clear: bool,
    escape: vec3<f32>,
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

struct World {
    scene: array<vec4<f32>>,
}

struct Placement {
    rows: array<vec4<u32>>,
}

struct History {
    atlas: array<vec4<f32>>,
}

var<private> sdfUnknown: bool;
var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> ddgiDecision: u32;
@group(0) @binding(1)
var<storage> unnamed: Frame;
@group(0) @binding(0)
var<storage> unnamed_1: World;
var<private> sdfNormal: mat3x3<f32>;
var<private> eps: f32;
var<private> traceLimit: f32;
var<workgroup> observations: array<vec4<f32>, 128>;
var<private> spacing: vec3<f32>;
@group(0) @binding(3)
var<storage, read_write> unnamed_2: Placement;
var<private> anchor: vec3<f32>;
var<workgroup> neighbor: array<vec4<f32>, 27>;
@group(0) @binding(2)
var<storage> unnamed_3: History;
var<workgroup> offsets: array<vec3<f32>, 5>;
var<workgroup> quality: array<u32, 5>;
var<workgroup> surface: array<u32, 384>;
var<workgroup> seen: array<u32, 384>;
var<workgroup> ranges: array<vec2<u32>, 8>;
var<workgroup> areaOf: array<f32, 384>;
var<workgroup> choose: u32;
var<workgroup> target_: array<u32, 2>;
var<workgroup> incomplete: atomic<u32>;
var<workgroup> writer: u32;
var<workgroup> cellCoord: vec3<i32>;
var<workgroup> lattice: vec3<i32>;
var<workgroup> previousOffset: vec3<f32>;
var<workgroup> requested: u32;
var<private> gl_WorkGroupID_1: vec3<u32>;

fn commitBest_u0028_u1_u003b(at: ptr<function, u32>) {
    var best: f32;
    var bestClear: bool;
    var chosen: vec3<f32>;
    var k: u32;
    var sum: f32;
    var c: u32;
    var i: u32;
    var index: u32;
    var clear: bool;
    var better: bool;
    var phi_2857_: bool;
    var phi_2879_: bool;
    var phi_2893_: bool;
    var phi_2894_: bool;

    best = -1f;
    bestClear = false;
    let _e123 = offsets[0i];
    chosen = _e123;
    k = 0u;
    loop {
        let _e124 = k;
        if (_e124 < 5u) {
            let _e126 = k;
            let _e128 = quality[_e126];
            if ((_e128 & 1u) == 0u) {
                continue;
            }
            sum = 0f;
            c = 0u;
            loop {
                let _e131 = c;
                if (_e131 < 8u) {
                    i = 0u;
                    loop {
                        let _e133 = i;
                        let _e134 = c;
                        let _e137 = ranges[_e134][1u];
                        if (_e133 < _e137) {
                            let _e139 = c;
                            let _e141 = i;
                            index = ((48u * _e139) + _e141);
                            let _e143 = index;
                            let _e145 = seen[_e143];
                            let _e146 = k;
                            if ((_e145 & (1u << bitcast<u32>(_e146))) != 0u) {
                                let _e151 = index;
                                let _e153 = areaOf[_e151];
                                let _e154 = sum;
                                sum = (_e154 + _e153);
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e156 = i;
                            i = (_e156 + bitcast<u32>(1i));
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e159 = c;
                    c = (_e159 + bitcast<u32>(1i));
                }
            }
            let _e162 = k;
            let _e164 = quality[_e162];
            clear = ((_e164 & 2u) != 0u);
            let _e167 = best;
            let _e168 = (_e167 < 0f);
            phi_2857_ = _e168;
            if !(_e168) {
                let _e170 = clear;
                let _e171 = bestClear;
                phi_2857_ = (_e170 && !(_e171));
            }
            let _e175 = phi_2857_;
            better = _e175;
            let _e176 = clear;
            let _e177 = bestClear;
            if (_e176 == _e177) {
                let _e179 = sum;
                let _e180 = best;
                let _e181 = (_e179 > _e180);
                phi_2894_ = _e181;
                if !(_e181) {
                    let _e183 = sum;
                    let _e184 = best;
                    let _e185 = (_e183 == _e184);
                    phi_2879_ = _e185;
                    if _e185 {
                        let _e186 = chosen;
                        let _e188 = offsets[0i];
                        phi_2879_ = any((_e186 != _e188));
                    }
                    let _e192 = phi_2879_;
                    phi_2893_ = _e192;
                    if _e192 {
                        let _e193 = k;
                        let _e195 = offsets[_e193];
                        let _e196 = spacing;
                        let _e199 = chosen;
                        let _e200 = spacing;
                        phi_2893_ = (length((_e195 / _e196)) < length((_e199 / _e200)));
                    }
                    let _e205 = phi_2893_;
                    phi_2894_ = _e205;
                }
                let _e207 = phi_2894_;
                better = _e207;
            }
            let _e208 = better;
            if _e208 {
                let _e209 = sum;
                best = _e209;
                let _e210 = clear;
                bestClear = _e210;
                let _e211 = k;
                let _e213 = offsets[_e211];
                chosen = _e213;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e214 = k;
            k = (_e214 + bitcast<u32>(1i));
        }
    }
    let _e217 = chosen;
    let _e219 = offsets[0i];
    if any((_e217 != _e219)) {
        let _e222 = (*at);
        let _e223 = chosen;
        let _e224 = bitcast<vec3<u32>>(_e223);
        unnamed_2.rows[_e222] = vec4<u32>(_e224.x, _e224.y, _e224.z, 1u);
    }
    return;
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e116 = (*turn)[0u];
    if _e116 {
        let _e117 = (*v);
        local = _e117.yzx;
    } else {
        let _e120 = (*turn)[1u];
        if _e120 {
            let _e121 = (*v);
            local_1 = _e121.zxy;
        } else {
            let _e123 = (*v);
            local_1 = _e123;
        }
        let _e124 = local_1;
        local = _e124;
    }
    let _e125 = local;
    return _e125;
}

fn sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(p: ptr<function, vec3<f32>>, turn_1: ptr<function, vec2<bool>>, s: ptr<function, vec2<f32>>, dz: ptr<function, f32>, a: ptr<function, vec3<f32>>, b: ptr<function, vec3<f32>>, c_1: ptr<function, vec3<f32>>) -> f32 {
    var param: vec3<f32>;
    var param_1: vec2<bool>;
    var param_2: vec3<f32>;
    var param_3: vec2<bool>;
    var param_4: vec3<f32>;
    var param_5: vec2<bool>;
    var u: vec2<f32>;
    var v_1: vec2<f32>;
    var w: vec2<f32>;
    var bary: vec3<f32>;
    var det: f32;
    var phi_685_: bool;
    var phi_686_: bool;

    let _e129 = (*a);
    let _e130 = (*p);
    param = (_e129 - _e130);
    let _e132 = (*turn_1);
    param_1 = _e132;
    let _e133 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e133;
    let _e134 = (*b);
    let _e135 = (*p);
    param_2 = (_e134 - _e135);
    let _e137 = (*turn_1);
    param_3 = _e137;
    let _e138 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e138;
    let _e139 = (*c_1);
    let _e140 = (*p);
    param_4 = (_e139 - _e140);
    let _e142 = (*turn_1);
    param_5 = _e142;
    let _e143 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c_1) = _e143;
    let _e144 = (*a);
    let _e146 = (*s);
    let _e148 = (*a)[2u];
    u = (_e144.xy - (_e146 * _e148));
    let _e151 = (*b);
    let _e153 = (*s);
    let _e155 = (*b)[2u];
    v_1 = (_e151.xy - (_e153 * _e155));
    let _e158 = (*c_1);
    let _e160 = (*s);
    let _e162 = (*c_1)[2u];
    w = (_e158.xy - (_e160 * _e162));
    let _e166 = v_1[0u];
    let _e168 = w[1u];
    let _e171 = v_1[1u];
    let _e173 = w[0u];
    let _e177 = w[0u];
    let _e179 = u[1u];
    let _e182 = w[1u];
    let _e184 = u[0u];
    let _e188 = u[0u];
    let _e190 = v_1[1u];
    let _e193 = u[1u];
    let _e195 = v_1[0u];
    bary = vec3<f32>(((_e166 * _e168) - (_e171 * _e173)), ((_e177 * _e179) - (_e182 * _e184)), ((_e188 * _e190) - (_e193 * _e195)));
    let _e200 = bary[0u];
    let _e202 = bary[1u];
    let _e205 = bary[2u];
    det = ((_e200 + _e202) + _e205);
    let _e207 = det;
    let _e208 = (_e207 == 0f);
    phi_686_ = _e208;
    if !(_e208) {
        let _e210 = bary;
        let _e212 = any((_e210 < vec3<f32>(0f, 0f, 0f)));
        phi_685_ = _e212;
        if _e212 {
            let _e213 = bary;
            phi_685_ = any((_e213 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e217 = phi_685_;
        phi_686_ = _e217;
    }
    let _e219 = phi_686_;
    if _e219 {
        return -1f;
    }
    let _e220 = bary;
    let _e222 = (*a)[2u];
    let _e224 = (*b)[2u];
    let _e226 = (*c_1)[2u];
    let _e229 = det;
    let _e230 = (*dz);
    return (dot(_e220, vec3<f32>(_e222, _e224, _e226)) / (_e229 * _e230));
}

fn infiniteBits_u0028_vf3_u003b(v_2: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e112 = (*v_2);
    return ((bitcast<vec3<u32>>(_e112) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e112 = (*v_3);
    return ((bitcast<vec3<u32>>(_e112) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn sdfIncomplete_u0028_() {
    sdfUnknown = true;
    return;
}

fn sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b(origin: ptr<function, vec3<f32>>, direction: ptr<function, vec3<f32>>, limit: ptr<function, f32>, epsilon: ptr<function, f32>, anyHit: ptr<function, bool>, best_1: ptr<function, f32>) -> i32 {
    var found: i32;
    var size: u32;
    var footer: vec4<u32>;
    var table: u32;
    var instance: u32;
    var row: u32;
    var h: vec4<u32>;
    var r0_: vec4<f32>;
    var r1_: vec4<f32>;
    var r2_: vec4<f32>;
    var axes: mat3x3<f32>;
    var p_1: vec3<f32>;
    var d: vec3<f32>;
    var grid: vec4<f32>;
    var dims: vec4<u32>;
    var width: f32;
    var start: vec3<f32>;
    var param_6: vec3<f32>;
    var param_7: vec3<f32>;
    var param_8: vec3<f32>;
    var param_9: vec3<f32>;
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
    var param_10: vec3<f32>;
    var param_11: vec2<bool>;
    var shear: vec2<f32>;
    var norm2_: f32;
    var budget: u32;
    var q: vec3<f32>;
    var param_12: vec3<f32>;
    var lookup: vec3<f32>;
    var cell: vec3<u32>;
    var index_1: u32;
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
    var j: u32;
    var range: u32;
    var lo: u32;
    var hi: u32;
    var paths: vec3<f32>;
    var exitT: f32;
    var j_1: u32;
    var id: u32;
    var a_1: u32;
    var distance_: f32;
    var param_13: vec3<f32>;
    var param_14: vec2<bool>;
    var param_15: vec2<f32>;
    var param_16: f32;
    var param_17: vec3<f32>;
    var param_18: vec3<f32>;
    var param_19: vec3<f32>;
    var phi_741_: bool;
    var phi_751_: bool;
    var phi_760_: bool;
    var phi_768_: bool;
    var phi_873_: bool;
    var phi_881_: bool;
    var phi_890_: bool;
    var phi_929_: bool;
    var phi_937_: bool;
    var phi_945_: bool;
    var phi_953_: bool;
    var phi_962_: bool;
    var phi_972_: bool;
    var phi_984_: bool;
    var phi_1064_: bool;
    var phi_1077_: bool;
    var phi_1306_: bool;
    var phi_1384_: bool;
    var phi_1463_: bool;
    var phi_1510_: bool;

    let _e192 = (*limit);
    (*best_1) = _e192;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.scene))));
    let _e197 = size;
    if (_e197 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e199 = size;
    let _e203 = unnamed_1.scene[(_e199 - 1u)];
    footer = bitcast<vec4<u32>>(_e203);
    let _e206 = footer[0u];
    let _e207 = (_e206 == 0u);
    phi_741_ = _e207;
    if !(_e207) {
        let _e210 = footer[0u];
        phi_741_ = (_e210 > 64u);
    }
    let _e213 = phi_741_;
    phi_751_ = _e213;
    if !(_e213) {
        let _e215 = size;
        let _e217 = footer[0u];
        phi_751_ = (_e215 <= (4u * _e217));
    }
    let _e221 = phi_751_;
    phi_760_ = _e221;
    if !(_e221) {
        let _e224 = footer[1u];
        let _e225 = size;
        phi_760_ = (_e224 > (_e225 / 2u));
    }
    let _e229 = phi_760_;
    phi_768_ = _e229;
    if !(_e229) {
        let _e232 = footer[2u];
        phi_768_ = (_e232 != 826688595u);
    }
    let _e235 = phi_768_;
    if _e235 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e236 = size;
    let _e239 = footer[0u];
    table = ((_e236 - 1u) - (4u * _e239));
    instance = 0u;
    loop {
        let _e242 = instance;
        let _e244 = footer[0u];
        if (_e242 < _e244) {
            let _e246 = table;
            let _e247 = instance;
            row = (_e246 + (4u * _e247));
            let _e250 = row;
            let _e253 = unnamed_1.scene[_e250];
            h = bitcast<vec4<u32>>(_e253);
            let _e255 = row;
            let _e259 = unnamed_1.scene[(_e255 + 1u)];
            r0_ = _e259;
            let _e260 = row;
            let _e264 = unnamed_1.scene[(_e260 + 2u)];
            r1_ = _e264;
            let _e265 = row;
            let _e269 = unnamed_1.scene[(_e265 + 3u)];
            r2_ = _e269;
            let _e270 = r0_;
            if all((_e270.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e274 = r0_;
            let _e275 = _e274.xyz;
            let _e276 = r1_;
            let _e277 = _e276.xyz;
            let _e278 = r2_;
            let _e279 = _e278.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e275.x, _e275.y, _e275.z), vec3<f32>(_e277.x, _e277.y, _e277.z), vec3<f32>(_e279.x, _e279.y, _e279.z));
            let _e293 = (*origin);
            let _e294 = axes;
            let _e297 = r0_[3u];
            let _e299 = r1_[3u];
            let _e301 = r2_[3u];
            p_1 = ((_e293 * _e294) + vec3<f32>(_e297, _e299, _e301));
            let _e304 = (*direction);
            let _e305 = axes;
            d = (_e304 * _e305);
            let _e308 = h[0u];
            let _e309 = size;
            let _e311 = (_e308 >= (_e309 - 3u));
            phi_873_ = _e311;
            if !(_e311) {
                let _e314 = h[2u];
                let _e315 = size;
                phi_873_ = (_e314 >= _e315);
            }
            let _e318 = phi_873_;
            phi_881_ = _e318;
            if !(_e318) {
                let _e321 = h[3u];
                let _e322 = size;
                phi_881_ = (_e321 >= _e322);
            }
            let _e325 = phi_881_;
            phi_890_ = _e325;
            if !(_e325) {
                let _e328 = h[1u];
                let _e330 = footer[1u];
                phi_890_ = (_e328 >= _e330);
            }
            let _e333 = phi_890_;
            if _e333 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e335 = h[0u];
            let _e339 = unnamed_1.scene[(_e335 + 1u)];
            grid = _e339;
            let _e341 = h[0u];
            let _e345 = unnamed_1.scene[(_e341 + 2u)];
            dims = bitcast<vec4<u32>>(_e345);
            let _e348 = grid[3u];
            width = _e348;
            let _e349 = p_1;
            let _e350 = grid;
            let _e353 = width;
            start = ((_e349 - _e350.xyz) / vec3(_e353));
            let _e356 = width;
            let _e358 = !((_e356 > 0f));
            phi_929_ = _e358;
            if !(_e358) {
                let _e360 = start;
                param_6 = _e360;
                let _e361 = nanBits_u0028_vf3_u003b((&param_6));
                phi_929_ = any(_e361);
            }
            let _e364 = phi_929_;
            phi_937_ = _e364;
            if !(_e364) {
                let _e366 = start;
                param_7 = _e366;
                let _e367 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_937_ = any(_e367);
            }
            let _e370 = phi_937_;
            phi_945_ = _e370;
            if !(_e370) {
                let _e372 = d;
                param_8 = _e372;
                let _e373 = nanBits_u0028_vf3_u003b((&param_8));
                phi_945_ = any(_e373);
            }
            let _e376 = phi_945_;
            phi_953_ = _e376;
            if !(_e376) {
                let _e378 = d;
                param_9 = _e378;
                let _e379 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_953_ = any(_e379);
            }
            let _e382 = phi_953_;
            phi_962_ = _e382;
            if !(_e382) {
                let _e384 = dims;
                phi_962_ = any((_e384.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e389 = phi_962_;
            phi_972_ = _e389;
            if !(_e389) {
                let _e391 = dims;
                phi_972_ = any((_e391.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e396 = phi_972_;
            phi_984_ = _e396;
            if !(_e396) {
                let _e399 = dims[3u];
                let _e401 = footer[1u];
                let _e403 = h[1u];
                phi_984_ = (_e399 > (_e401 - _e403));
            }
            let _e407 = phi_984_;
            if _e407 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e408 = width;
            let _e410 = d;
            let _e411 = d;
            inv = (vec3(_e408) / select(_e410, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e411 == vec3<f32>(0f, 0f, 0f))));
            let _e415 = start;
            let _e417 = inv;
            nearT = (-(_e415) * _e417);
            let _e419 = dims;
            let _e422 = start;
            let _e424 = inv;
            farT = ((vec3<f32>(_e419.xyz) - _e422) * _e424);
            let _e426 = nearT;
            let _e427 = farT;
            first = min(_e426, _e427);
            let _e429 = nearT;
            let _e430 = farT;
            last = max(_e429, _e430);
            let _e432 = (*epsilon);
            let _e434 = first[0u];
            let _e436 = first[1u];
            let _e438 = first[2u];
            t = max(_e432, max(_e434, max(_e436, _e438)));
            let _e442 = (*best_1);
            let _e444 = last[0u];
            let _e446 = last[1u];
            let _e448 = last[2u];
            stop = min(_e442, min(_e444, min(_e446, _e448)));
            let _e452 = t;
            let _e453 = stop;
            if (_e452 >= _e453) {
                continue;
            }
            let _e455 = d;
            ad = abs(_e455);
            let _e458 = ad[0u];
            let _e460 = ad[1u];
            let _e461 = (_e458 > _e460);
            phi_1064_ = _e461;
            if _e461 {
                let _e463 = ad[0u];
                let _e465 = ad[2u];
                phi_1064_ = (_e463 > _e465);
            }
            let _e468 = phi_1064_;
            let _e470 = ad[1u];
            let _e472 = ad[0u];
            let _e473 = (_e470 >= _e472);
            phi_1077_ = _e473;
            if _e473 {
                let _e475 = ad[1u];
                let _e477 = ad[2u];
                phi_1077_ = (_e475 > _e477);
            }
            let _e480 = phi_1077_;
            turn_2 = vec2<bool>(_e468, _e480);
            let _e482 = d;
            param_10 = _e482;
            let _e483 = turn_2;
            param_11 = _e483;
            let _e484 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e484;
            let _e485 = aligned;
            let _e488 = aligned[2u];
            shear = (_e485.xy / vec2(_e488));
            let _e491 = d;
            let _e492 = d;
            norm2_ = dot(_e491, _e492);
            let _e495 = dims[0u];
            let _e498 = dims[1u];
            let _e501 = dims[2u];
            budget = (4u * (((4u + _e495) + _e498) + _e501));
            loop {
                let _e504 = t;
                let _e505 = stop;
                if (_e504 < _e505) {
                    let _e507 = budget;
                    budget = (_e507 - bitcast<u32>(1i));
                    if (_e507 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e511 = start;
                    let _e512 = d;
                    let _e513 = t;
                    let _e514 = width;
                    let _e518 = dims;
                    q = clamp((_e511 + (_e512 * (_e513 / _e514))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e518.xyz));
                    let _e522 = q;
                    param_12 = _e522;
                    let _e523 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e523) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e525 = q;
                    let _e526 = d;
                    lookup = (_e525 + (sign(_e526) * 0.0005f));
                    let _e530 = lookup;
                    let _e533 = dims;
                    cell = min(vec3<u32>(max(_e530, vec3<f32>(0f, 0f, 0f))), (_e533.xyz - vec3(1u)));
                    let _e539 = cell[0u];
                    let _e541 = dims[0u];
                    let _e543 = cell[1u];
                    let _e545 = dims[1u];
                    let _e547 = cell[2u];
                    index_1 = (_e539 + (_e541 * (_e543 + (_e545 * _e547))));
                    let _e553 = h[0u];
                    let _e555 = index_1;
                    slot = ((_e553 + 3u) + (_e555 / 2u));
                    let _e558 = slot;
                    let _e559 = size;
                    if (_e558 >= (_e559 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e562 = slot;
                    let _e565 = unnamed_1.scene[_e562];
                    pair = _e565;
                    let _e566 = index_1;
                    if ((_e566 & 1u) == 0u) {
                        let _e569 = pair;
                        local_2 = _e569.xy;
                    } else {
                        let _e571 = pair;
                        local_2 = _e571.zw;
                    }
                    let _e573 = local_2;
                    info = _e573;
                    let _e574 = q;
                    let _e575 = cell;
                    f = (_e574 - vec3<f32>(_e575));
                    let _e578 = f;
                    let _e581 = width;
                    off = ((_e578 - vec3(0.5f)) * _e581);
                    let _e584 = info[0u];
                    let _e586 = width;
                    radius = max(0f, (abs(_e584) - (0.001f * _e586)));
                    let _e590 = d;
                    let _e591 = off;
                    along = dot(_e590, _e591);
                    let _e593 = radius;
                    let _e594 = radius;
                    let _e596 = off;
                    let _e597 = off;
                    inside = ((_e593 * _e594) - dot(_e596, _e597));
                    let _e600 = inside;
                    if (_e600 > 0f) {
                        let _e602 = inside;
                        let _e603 = norm2_;
                        let _e605 = along;
                        let _e606 = along;
                        let _e610 = along;
                        let _e612 = norm2_;
                        local_3 = ((sqrt(((_e602 * _e603) + (_e605 * _e606))) - _e610) * (0.999995f / _e612));
                    } else {
                        local_3 = 0f;
                    }
                    let _e615 = local_3;
                    safe = _e615;
                    let _e616 = safe;
                    let _e617 = width;
                    if (_e616 > _e617) {
                        let _e619 = safe;
                        let _e620 = t;
                        t = (_e620 + _e619);
                        continue;
                    }
                    let _e623 = info[1u];
                    tagged = bitcast<u32>(_e623);
                    let _e625 = tagged;
                    begin = (_e625 & 2147483647u);
                    let _e627 = index_1;
                    if ((_e627 & 1u) == 0u) {
                        let _e631 = pair[3u];
                        local_4 = _e631;
                    } else {
                        let _e632 = slot;
                        let _e637 = unnamed_1.scene[(_e632 + 1u)][1u];
                        local_4 = _e637;
                    }
                    let _e638 = local_4;
                    end = (bitcast<u32>(_e638) & 2147483647u);
                    let _e641 = begin;
                    let _e642 = end;
                    let _e643 = (_e641 > _e642);
                    phi_1306_ = _e643;
                    if !(_e643) {
                        let _e645 = end;
                        let _e646 = size;
                        let _e648 = h[2u];
                        phi_1306_ = (_e645 > (4u * (_e646 - _e648)));
                    }
                    let _e653 = phi_1306_;
                    if _e653 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e654 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e654);
                    let _e656 = tagged;
                    let _e657 = begin;
                    if (_e656 != _e657) {
                        let _e659 = end;
                        let _e660 = begin;
                        if ((_e659 - _e660) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e663 = lookup;
                        let _e664 = cell;
                        child = min(vec3<u32>(max(((_e663 - vec3<f32>(_e664)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e671 = begin;
                        let _e673 = child[0u];
                        let _e676 = child[1u];
                        let _e680 = child[2u];
                        j = (((_e671 + _e673) + (4u * _e676)) + (16u * _e680));
                        let _e684 = h[2u];
                        let _e685 = j;
                        let _e688 = j;
                        let _e693 = unnamed_1.scene[(_e684 + (_e685 / 4u))][(_e688 % 4u)];
                        range = bitcast<u32>(_e693);
                        let _e695 = range;
                        lo = (_e695 & 65535u);
                        let _e697 = range;
                        hi = (_e697 >> bitcast<u32>(16u));
                        let _e700 = lo;
                        let _e702 = lo;
                        let _e703 = hi;
                        let _e705 = ((_e700 < 64u) || (_e702 > _e703));
                        phi_1384_ = _e705;
                        if !(_e705) {
                            let _e707 = hi;
                            let _e708 = end;
                            let _e709 = begin;
                            phi_1384_ = (_e707 > (_e708 - _e709));
                        }
                        let _e713 = phi_1384_;
                        if _e713 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e714 = begin;
                        let _e715 = hi;
                        end = (_e714 + _e715);
                        let _e717 = lo;
                        let _e718 = begin;
                        begin = (_e718 + _e717);
                        let _e720 = child;
                        let _e722 = boundary;
                        boundary = ((vec3<f32>(_e720) + _e722) * 0.25f);
                    }
                    let _e725 = boundary;
                    let _e726 = f;
                    let _e728 = inv;
                    let _e730 = d;
                    paths = select(((_e725 - _e726) * _e728), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e730 == vec3<f32>(0f, 0f, 0f)));
                    let _e733 = t;
                    let _e735 = paths[0u];
                    let _e737 = paths[1u];
                    let _e739 = paths[2u];
                    let _e744 = width;
                    exitT = ((_e733 + max(0f, min(_e735, min(_e737, _e739)))) + (_e744 * 0.00025f));
                    let _e747 = begin;
                    j_1 = _e747;
                    loop {
                        let _e748 = j_1;
                        let _e749 = end;
                        if (_e748 < _e749) {
                            let _e752 = h[2u];
                            let _e753 = j_1;
                            let _e756 = j_1;
                            let _e761 = unnamed_1.scene[(_e752 + (_e753 / 4u))][(_e756 % 4u)];
                            id = bitcast<u32>(_e761);
                            let _e763 = id;
                            let _e765 = dims[3u];
                            let _e766 = (_e763 >= _e765);
                            phi_1463_ = _e766;
                            if !(_e766) {
                                let _e768 = id;
                                let _e769 = size;
                                let _e771 = h[3u];
                                phi_1463_ = (_e768 >= ((_e769 - _e771) / 3u));
                            }
                            let _e776 = phi_1463_;
                            if _e776 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e778 = h[3u];
                            let _e779 = id;
                            a_1 = (_e778 + (3u * _e779));
                            let _e782 = a_1;
                            let _e783 = a_1;
                            let _e785 = a_1;
                            let _e787 = p_1;
                            param_13 = _e787;
                            let _e788 = turn_2;
                            param_14 = _e788;
                            let _e789 = shear;
                            param_15 = _e789;
                            let _e791 = aligned[2u];
                            param_16 = _e791;
                            let _e794 = unnamed_1.scene[_e782];
                            param_17 = _e794.xyz;
                            let _e798 = unnamed_1.scene[(_e783 + 1u)];
                            param_18 = _e798.xyz;
                            let _e802 = unnamed_1.scene[(_e785 + 2u)];
                            param_19 = _e802.xyz;
                            let _e804 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e804;
                            let _e805 = distance_;
                            let _e806 = (*epsilon);
                            let _e807 = (_e805 >= _e806);
                            phi_1510_ = _e807;
                            if _e807 {
                                let _e808 = distance_;
                                let _e809 = (*best_1);
                                phi_1510_ = (_e808 < _e809);
                            }
                            let _e812 = phi_1510_;
                            if _e812 {
                                let _e813 = (*anyHit);
                                if _e813 {
                                    let _e814 = j_1;
                                    end = _e814;
                                    let _e815 = t;
                                    stop = _e815;
                                    let _e817 = footer[0u];
                                    instance = _e817;
                                }
                                let _e818 = distance_;
                                (*best_1) = _e818;
                                let _e820 = h[1u];
                                let _e821 = id;
                                found = bitcast<i32>((_e820 + _e821));
                                let _e824 = axes;
                                sdfNormal = _e824;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e825 = j_1;
                            j_1 = (_e825 + bitcast<u32>(1i));
                        }
                    }
                    let _e828 = stop;
                    let _e829 = (*best_1);
                    stop = min(_e828, _e829);
                    let _e831 = exitT;
                    let _e832 = t;
                    let _e833 = safe;
                    t = max(_e831, (_e832 + _e833));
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
            let _e836 = instance;
            instance = (_e836 + bitcast<u32>(1i));
        }
    }
    let _e839 = found;
    return _e839;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_4: vec3<f32>;
    var normal: vec3<f32>;
    var denom: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_1618_: bool;

    let _e122 = (*light).u;
    u_1 = _e122.xyz;
    let _e125 = (*light).v;
    v_4 = _e125.xyz;
    let _e127 = u_1;
    let _e128 = v_4;
    normal = cross(_e127, _e128);
    let _e130 = normal;
    let _e131 = (*d_1);
    denom = dot(_e130, _e131);
    let _e133 = denom;
    if (_e133 == 0f) {
        let _e135 = (*limit_1);
        return _e135;
    }
    let _e136 = normal;
    let _e138 = (*light).center;
    let _e140 = (*p_2);
    let _e143 = denom;
    t_1 = (dot(_e136, (_e138.xyz - _e140)) / _e143);
    let _e145 = t_1;
    let _e148 = unnamed.originBias[3u];
    let _e151 = t_1;
    let _e152 = (*limit_1);
    if !(((_e145 > (_e148 * 0.004f)) && (_e151 < _e152))) {
        let _e156 = (*limit_1);
        return _e156;
    }
    let _e157 = (*p_2);
    let _e159 = (*light).center;
    let _e162 = t_1;
    let _e163 = (*d_1);
    q_1 = ((_e157 - _e159.xyz) + (_e163 * _e162));
    let _e166 = q_1;
    let _e167 = u_1;
    let _e170 = u_1;
    let _e171 = u_1;
    let _e173 = (abs(dot(_e166, _e167)) <= dot(_e170, _e171));
    phi_1618_ = _e173;
    if _e173 {
        let _e174 = q_1;
        let _e175 = v_4;
        let _e178 = v_4;
        let _e179 = v_4;
        phi_1618_ = (abs(dot(_e174, _e175)) <= dot(_e178, _e179));
    }
    let _e183 = phi_1618_;
    let _e184 = t_1;
    let _e185 = (*limit_1);
    return select(_e185, _e184, _e183);
}

fn panelCount_u0028_() -> u32 {
    let _e113 = unnamed.counts[3u];
    return min(_e113, 8u);
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e112 = (*x);
    return ((bitcast<u32>(_e112) & 2147483647u) == 2139095040u);
}

fn finite3_u0028_vf3_u003b(v_5: ptr<function, vec3<f32>>) -> bool {
    var param_20: vec3<f32>;
    var param_21: vec3<f32>;
    var phi_1636_: bool;

    let _e114 = (*v_5);
    param_20 = _e114;
    let _e115 = nanBits_u0028_vf3_u003b((&param_20));
    let _e117 = !(any(_e115));
    phi_1636_ = _e117;
    if _e117 {
        let _e118 = (*v_5);
        param_21 = _e118;
        let _e119 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_1636_ = !(any(_e119));
    }
    let _e123 = phi_1636_;
    return _e123;
}

fn tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b(p_3: ptr<function, vec3<f32>>, d_2: ptr<function, vec3<f32>>, limit_2: ptr<function, f32>, back: ptr<function, bool>) -> f32 {
    var param_22: vec3<f32>;
    var param_23: vec3<f32>;
    var param_24: f32;
    var i_1: u32;
    var param_25: Panel;
    var param_26: vec3<f32>;
    var param_27: vec3<f32>;
    var param_28: f32;
    var id_1: i32;
    var t_2: f32;
    var param_29: vec3<f32>;
    var param_30: vec3<f32>;
    var param_31: f32;
    var param_32: f32;
    var param_33: bool;
    var param_34: f32;
    var phi_1650_: bool;
    var phi_1660_: bool;
    var phi_1667_: bool;
    var phi_1741_: bool;

    (*back) = false;
    let _e131 = (*p_3);
    param_22 = _e131;
    let _e132 = finite3_u0028_vf3_u003b((&param_22));
    let _e133 = !(_e132);
    phi_1650_ = _e133;
    if !(_e133) {
        let _e135 = (*d_2);
        param_23 = _e135;
        let _e136 = finite3_u0028_vf3_u003b((&param_23));
        phi_1650_ = !(_e136);
    }
    let _e139 = phi_1650_;
    phi_1660_ = _e139;
    if !(_e139) {
        let _e141 = (*limit_2);
        let _e142 = eps;
        phi_1660_ = !((_e141 > _e142));
    }
    let _e146 = phi_1660_;
    phi_1667_ = _e146;
    if !(_e146) {
        let _e148 = (*limit_2);
        param_24 = _e148;
        let _e149 = infiniteBits_u0028_f1_u003b((&param_24));
        phi_1667_ = _e149;
    }
    let _e151 = phi_1667_;
    if _e151 {
        let _e152 = (*limit_2);
        return _e152;
    }
    i_1 = 0u;
    loop {
        let _e153 = i_1;
        let _e154 = panelCount_u0028_();
        if (_e153 < _e154) {
            let _e156 = i_1;
            let _e159 = unnamed.panels[_e156];
            param_25.center = _e159.center;
            param_25.u = _e159.u;
            param_25.v = _e159.v;
            param_25.radiance = _e159.radiance;
            let _e168 = (*p_3);
            param_26 = _e168;
            let _e169 = (*d_2);
            param_27 = _e169;
            let _e170 = (*limit_2);
            param_28 = _e170;
            let _e171 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_25), (&param_26), (&param_27), (&param_28));
            (*limit_2) = _e171;
            continue;
        } else {
            break;
        }
        continuing {
            let _e172 = i_1;
            i_1 = (_e172 + bitcast<u32>(1i));
        }
    }
    let _e175 = (*limit_2);
    let _e176 = eps;
    if !((_e175 > _e176)) {
        let _e179 = (*limit_2);
        return _e179;
    }
    let _e180 = (*p_3);
    param_29 = _e180;
    let _e181 = (*d_2);
    param_30 = _e181;
    let _e182 = (*limit_2);
    param_31 = _e182;
    let _e183 = eps;
    param_32 = _e183;
    param_33 = false;
    let _e184 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_29), (&param_30), (&param_31), (&param_32), (&param_33), (&param_34));
    let _e185 = param_34;
    t_2 = _e185;
    id_1 = _e184;
    let _e186 = id_1;
    let _e187 = (_e186 >= 0i);
    phi_1741_ = _e187;
    if _e187 {
        let _e188 = sdfNormal;
        let _e189 = id_1;
        let _e194 = unnamed_1.scene[(2u * bitcast<u32>(_e189))];
        let _e197 = (*d_2);
        phi_1741_ = (dot((_e188 * _e194.xyz), _e197) > 0f);
    }
    let _e201 = phi_1741_;
    (*back) = _e201;
    let _e202 = t_2;
    return _e202;
}

fn covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b(offsetPos: ptr<function, vec3<f32>>, point: ptr<function, vec3<f32>>, normal_1: ptr<function, vec3<f32>>) -> bool {
    var delta: vec3<f32>;
    var distance_1: f32;
    var param_35: f32;
    var back_1: bool;
    var param_36: vec3<f32>;
    var param_37: vec3<f32>;
    var param_38: f32;
    var param_39: bool;
    var phi_1773_: bool;

    let _e122 = (*offsetPos);
    let _e123 = (*point);
    delta = (_e122 - _e123);
    let _e125 = delta;
    let _e126 = (*normal_1);
    let _e128 = eps;
    if !((dot(_e125, _e126) > _e128)) {
        return false;
    }
    let _e131 = delta;
    distance_1 = length(_e131);
    let _e133 = distance_1;
    let _e134 = eps;
    let _e137 = !((_e133 > (2f * _e134)));
    phi_1773_ = _e137;
    if !(_e137) {
        let _e139 = distance_1;
        param_35 = _e139;
        let _e140 = infiniteBits_u0028_f1_u003b((&param_35));
        phi_1773_ = _e140;
    }
    let _e142 = phi_1773_;
    if _e142 {
        return false;
    }
    let _e143 = delta;
    let _e144 = distance_1;
    let _e147 = distance_1;
    let _e148 = eps;
    let _e150 = (*point);
    param_36 = _e150;
    param_37 = (_e143 / vec3(_e144));
    param_38 = (_e147 - _e148);
    let _e151 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_36), (&param_37), (&param_38), (&param_39));
    let _e152 = param_39;
    back_1 = _e152;
    let _e153 = distance_1;
    let _e154 = eps;
    return (_e151 >= (_e153 - _e154));
}

fn score_u0028_u1_u003b(index_2: ptr<function, u32>) {
    var w_1: u32;
    var pt: vec3<f32>;
    var normal_2: vec3<f32>;
    var mask: u32;
    var k_1: u32;
    var param_40: vec3<f32>;
    var param_41: vec3<f32>;
    var param_42: vec3<f32>;
    var phi_2765_: bool;

    let _e120 = (*index_2);
    let _e122 = surface[_e120];
    w_1 = _e122;
    let _e123 = w_1;
    if (_e123 == 0u) {
        return;
    }
    let _e125 = w_1;
    let _e128 = unnamed_2.rows[_e125];
    pt = bitcast<vec3<f32>>(_e128.xyz);
    let _e131 = w_1;
    let _e135 = unnamed_2.rows[(_e131 + 1u)];
    normal_2 = bitcast<vec3<f32>>(_e135.xyz);
    let _e138 = (*index_2);
    let _e140 = seen[_e138];
    mask = _e140;
    k_1 = 1u;
    loop {
        let _e141 = k_1;
        if (_e141 < 5u) {
            let _e143 = k_1;
            let _e145 = quality[_e143];
            let _e147 = ((_e145 & 1u) != 0u);
            phi_2765_ = _e147;
            if _e147 {
                let _e148 = anchor;
                let _e149 = k_1;
                let _e151 = offsets[_e149];
                param_40 = (_e148 + _e151);
                let _e153 = pt;
                param_41 = _e153;
                let _e154 = normal_2;
                param_42 = _e154;
                let _e155 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_40), (&param_41), (&param_42));
                phi_2765_ = _e155;
            }
            let _e157 = phi_2765_;
            if _e157 {
                let _e158 = k_1;
                let _e161 = mask;
                mask = (_e161 | (1u << bitcast<u32>(_e158)));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e163 = k_1;
            k_1 = (_e163 + bitcast<u32>(1i));
        }
    }
    let _e166 = (*index_2);
    let _e167 = mask;
    seen[_e166] = _e167;
    return;
}

fn duplicate_u0028_u1_u003b(k_2: ptr<function, u32>) -> bool {
    var j_2: u32;

    j_2 = 0u;
    loop {
        let _e113 = j_2;
        let _e114 = (*k_2);
        if (_e113 < _e114) {
            let _e116 = (*k_2);
            let _e118 = offsets[_e116];
            let _e119 = j_2;
            let _e121 = offsets[_e119];
            if all((_e118 == _e121)) {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e124 = j_2;
            j_2 = (_e124 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn boundOffset_u0028_vf3_u003b(v_6: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e112 = (*v_6);
    let _e113 = (*v_6);
    let _e114 = spacing;
    return (_e112 * min(1f, (0.44999f / max(length((_e113 / _e114)), 0.000000000001f))));
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e113 = gl_LocalInvocationIndex_1;
    if (_e113 == 0u) {
        let _e115 = (*value);
        ddgiDecision = _e115;
    }
    let _e116 = workgroupUniformLoad(&ddgiDecision); result = _e116;
    let _e117 = result;
    return _e117;
}

fn findTargets_u0028_() {
    var best_2: f32;
    var second: f32;
    var c_2: u32;
    var i_2: u32;
    var index_3: u32;
    var w_2: u32;
    var area: f32;
    var phi_2680_: bool;

    let _e119 = quality[0i];
    choose = select(0u, 1u, (_e119 != 3u));
    target_[1i] = 0u;
    target_[0i] = 0u;
    best_2 = 0f;
    second = 0f;
    c_2 = 0u;
    loop {
        let _e124 = c_2;
        if (_e124 < 8u) {
            i_2 = 0u;
            loop {
                let _e126 = i_2;
                let _e127 = c_2;
                let _e130 = ranges[_e127][1u];
                if (_e126 < _e130) {
                    let _e132 = c_2;
                    let _e134 = i_2;
                    index_3 = ((48u * _e132) + _e134);
                    let _e136 = index_3;
                    let _e138 = surface[_e136];
                    w_2 = _e138;
                    let _e139 = w_2;
                    let _e140 = (_e139 == 0u);
                    phi_2680_ = _e140;
                    if !(_e140) {
                        let _e142 = index_3;
                        let _e144 = seen[_e142];
                        phi_2680_ = (_e144 != 0u);
                    }
                    let _e147 = phi_2680_;
                    if _e147 {
                        continue;
                    }
                    choose = 1u;
                    let _e148 = index_3;
                    let _e150 = areaOf[_e148];
                    area = _e150;
                    let _e151 = area;
                    let _e152 = best_2;
                    if (_e151 > _e152) {
                        let _e155 = target_[0i];
                        target_[1i] = _e155;
                        let _e157 = best_2;
                        second = _e157;
                        let _e158 = w_2;
                        target_[0i] = _e158;
                        let _e160 = area;
                        best_2 = _e160;
                    } else {
                        let _e161 = area;
                        let _e162 = second;
                        if (_e161 > _e162) {
                            let _e164 = w_2;
                            target_[1i] = _e164;
                            let _e166 = area;
                            second = _e166;
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e167 = i_2;
                    i_2 = (_e167 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e170 = c_2;
            c_2 = (_e170 + bitcast<u32>(1i));
        }
    }
    return;
}

fn corner_u0028_u1_u003b(i_3: ptr<function, u32>) -> vec3<i32> {
    let _e112 = (*i_3);
    let _e115 = (*i_3);
    let _e120 = (*i_3);
    return vec3<i32>(bitcast<i32>((_e112 & 1u)), bitcast<i32>(((_e115 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e120 >> bitcast<u32>(2u))));
}

fn findRequired_u0028_u1_u003b(index_4: ptr<function, u32>) {
    var c_3: u32;
    var i_4: u32;
    var w_3: u32;
    var pt_1: vec3<f32>;
    var normal_3: vec3<f32>;
    var j_3: u32;
    var q_2: vec3<i32>;
    var param_43: u32;
    var param_44: u32;
    var meta_: vec4<f32>;
    var param_45: vec3<f32>;
    var param_46: vec3<f32>;
    var param_47: vec3<f32>;
    var param_48: vec3<f32>;
    var param_49: vec3<f32>;
    var param_50: vec3<f32>;
    var phi_2591_: bool;
    var phi_2626_: bool;

    let _e128 = (*index_4);
    c_3 = (_e128 / 48u);
    let _e130 = (*index_4);
    i_4 = (_e130 % 48u);
    let _e132 = (*index_4);
    surface[_e132] = 0u;
    let _e134 = (*index_4);
    seen[_e134] = 0u;
    let _e136 = i_4;
    let _e137 = c_3;
    let _e140 = ranges[_e137][1u];
    if (_e136 >= _e140) {
        return;
    }
    let _e142 = c_3;
    let _e145 = ranges[_e142][0u];
    let _e146 = i_4;
    w_3 = (_e145 + (2u * _e146));
    let _e149 = w_3;
    let _e152 = unnamed_2.rows[_e149];
    pt_1 = bitcast<vec3<f32>>(_e152.xyz);
    let _e155 = w_3;
    let _e159 = unnamed_2.rows[(_e155 + 1u)];
    normal_3 = bitcast<vec3<f32>>(_e159.xyz);
    let _e164 = unnamed.frame[0u];
    if (_e164 != 0u) {
        j_3 = 0u;
        loop {
            let _e166 = j_3;
            if (_e166 < 8u) {
                let _e168 = j_3;
                let _e169 = c_3;
                if (_e168 == _e169) {
                    continue;
                }
                let _e171 = j_3;
                param_43 = _e171;
                let _e172 = corner_u0028_u1_u003b((&param_43));
                let _e174 = c_3;
                param_44 = _e174;
                let _e175 = corner_u0028_u1_u003b((&param_44));
                q_2 = ((vec3<i32>(1i, 1i, 1i) + _e172) - _e175);
                let _e178 = q_2[0u];
                let _e180 = q_2[1u];
                let _e184 = q_2[2u];
                let _e188 = neighbor[((_e178 + (3i * _e180)) + (9i * _e184))];
                meta_ = _e188;
                let _e190 = meta_[3u];
                let _e191 = (_e190 > 0f);
                phi_2591_ = _e191;
                if _e191 {
                    let _e192 = meta_;
                    param_45 = _e192.xyz;
                    let _e194 = pt_1;
                    param_46 = _e194;
                    let _e195 = normal_3;
                    param_47 = _e195;
                    let _e196 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_45), (&param_46), (&param_47));
                    phi_2591_ = _e196;
                }
                let _e198 = phi_2591_;
                if _e198 {
                    return;
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e199 = j_3;
                j_3 = (_e199 + bitcast<u32>(1i));
            }
        }
    }
    let _e202 = (*index_4);
    let _e203 = w_3;
    let _e207 = unnamed_2.rows[_e203][3u];
    areaOf[_e202] = bitcast<f32>(_e207);
    let _e210 = (*index_4);
    let _e211 = w_3;
    surface[_e210] = _e211;
    let _e214 = quality[0i];
    let _e216 = ((_e214 & 1u) != 0u);
    phi_2626_ = _e216;
    if _e216 {
        let _e217 = anchor;
        let _e219 = offsets[0i];
        param_48 = (_e217 + _e219);
        let _e221 = pt_1;
        param_49 = _e221;
        let _e222 = normal_3;
        param_50 = _e222;
        let _e223 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_48), (&param_49), (&param_50));
        phi_2626_ = _e223;
    }
    let _e225 = phi_2626_;
    if _e225 {
        let _e226 = (*index_4);
        seen[_e226] = 1u;
    }
    return;
}

fn inspect_u0028_vf3_u003b_f1_u003b_u1_u003b(p_4: ptr<function, vec3<f32>>, inset: ptr<function, f32>, start_1: ptr<function, u32>) -> Clearance {
    var backs: u32;
    var nearBack: f32;
    var nearFront: f32;
    var farFront: f32;
    var backDir: vec3<f32>;
    var frontDir: vec3<f32>;
    var farDir: vec3<f32>;
    var limit_3: f32;
    var nearby: bool;
    var i_5: u32;
    var hit: vec4<f32>;
    var d_3: vec3<f32>;
    var t_3: f32;
    var back_2: bool;
    var opposite: f32;
    var unused: bool;
    var param_51: vec3<f32>;
    var param_52: vec3<f32>;
    var param_53: f32;
    var param_54: bool;
    var inside_1: bool;
    var escape: vec3<f32>;
    var local_5: vec3<f32>;
    var phi_1904_: bool;
    var phi_1905_: bool;
    var phi_1975_: bool;

    backs = 0u;
    nearBack = 1000000000000000000000000000000f;
    nearFront = 1000000000000000000000000000000f;
    farFront = 0f;
    backDir = vec3<f32>(0f, 0f, 0f);
    frontDir = vec3<f32>(0f, 0f, 0f);
    farDir = vec3<f32>(0f, 0f, 0f);
    let _e137 = traceLimit;
    limit_3 = _e137;
    nearby = false;
    i_5 = 0u;
    loop {
        let _e138 = i_5;
        if (_e138 < 32u) {
            let _e140 = (*start_1);
            let _e141 = i_5;
            let _e144 = observations[(_e140 + _e141)];
            hit = _e144;
            let _e145 = hit;
            d_3 = _e145.xyz;
            let _e148 = hit[3u];
            t_3 = abs(_e148);
            let _e151 = hit[3u];
            back_2 = (_e151 < 0f);
            let _e153 = back_2;
            if _e153 {
                let _e154 = backs;
                backs = (_e154 + bitcast<u32>(1i));
                let _e157 = t_3;
                let _e158 = nearBack;
                if (_e157 < _e158) {
                    let _e160 = t_3;
                    nearBack = _e160;
                    let _e161 = d_3;
                    backDir = _e161;
                }
            } else {
                let _e162 = nearby;
                phi_1905_ = _e162;
                if !(_e162) {
                    let _e164 = t_3;
                    let _e165 = limit_3;
                    let _e166 = (_e164 < _e165);
                    phi_1904_ = _e166;
                    if _e166 {
                        let _e167 = d_3;
                        let _e169 = t_3;
                        let _e171 = spacing;
                        phi_1904_ = all(((abs(_e167) * _e169) <= _e171));
                    }
                    let _e175 = phi_1904_;
                    phi_1905_ = _e175;
                }
                let _e177 = phi_1905_;
                nearby = _e177;
                let _e178 = t_3;
                let _e179 = nearFront;
                if (_e178 < _e179) {
                    let _e181 = t_3;
                    nearFront = _e181;
                    let _e182 = d_3;
                    frontDir = _e182;
                } else {
                    let _e183 = t_3;
                    let _e184 = farFront;
                    if (_e183 > _e184) {
                        let _e186 = t_3;
                        farFront = _e186;
                        let _e187 = d_3;
                        farDir = _e187;
                    }
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e188 = i_5;
            i_5 = (_e188 + bitcast<u32>(1i));
        }
    }
    let _e191 = nearFront;
    let _e192 = (*inset);
    if (_e191 < _e192) {
        let _e194 = frontDir;
        let _e196 = (*inset);
        let _e198 = (*p_4);
        param_51 = _e198;
        param_52 = -(_e194);
        param_53 = (2f * _e196);
        let _e199 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_51), (&param_52), (&param_53), (&param_54));
        let _e200 = param_54;
        unused = _e200;
        opposite = _e199;
        let _e201 = (*inset);
        let _e202 = nearFront;
        let _e203 = opposite;
        (*inset) = min(_e201, (0.5f * (_e202 + _e203)));
    }
    let _e207 = backs;
    inside_1 = (_e207 >= 8u);
    let _e209 = inside_1;
    if _e209 {
        let _e210 = backDir;
        let _e211 = nearBack;
        let _e212 = (*inset);
        local_5 = (_e210 * (_e211 + (0.5f * _e212)));
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e216 = local_5;
    escape = _e216;
    let _e217 = inside_1;
    let _e219 = nearFront;
    let _e220 = (*inset);
    let _e222 = (!(_e217) && (_e219 < _e220));
    phi_1975_ = _e222;
    if _e222 {
        let _e223 = frontDir;
        let _e224 = farDir;
        phi_1975_ = (dot(_e223, _e224) <= 0f);
    }
    let _e228 = phi_1975_;
    if _e228 {
        let _e229 = farDir;
        escape = _e229;
    }
    let _e230 = inside_1;
    let _e232 = nearby;
    let _e234 = nearFront;
    let _e235 = (*inset);
    let _e237 = escape;
    return Clearance((!(_e230) && _e232), (_e234 >= _e235), _e237);
}

fn assess_u0028_u1_u003b_u1_u003b_f1_u003b(k_3: ptr<function, u32>, start_2: ptr<function, u32>, inset_1: ptr<function, f32>) -> vec3<f32> {
    var test: Clearance;
    var param_55: vec3<f32>;
    var param_56: f32;
    var param_57: u32;

    let _e118 = anchor;
    let _e119 = (*k_3);
    let _e121 = offsets[_e119];
    param_55 = (_e118 + _e121);
    let _e123 = (*inset_1);
    param_56 = _e123;
    let _e124 = (*start_2);
    param_57 = _e124;
    let _e125 = inspect_u0028_vf3_u003b_f1_u003b_u1_u003b((&param_55), (&param_56), (&param_57));
    test = _e125;
    let _e126 = (*k_3);
    let _e128 = test.valid;
    let _e131 = test.clear;
    quality[_e126] = (select(0u, 1u, _e128) | (select(0u, 1u, _e131) << bitcast<u32>(1u)));
    let _e138 = test.escape;
    return _e138;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e112 = unnamed.counts;
    return clamp(_e112.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_6: vec4<u32>;

    let _e113 = (*level);
    if (_e113 == 0u) {
        let _e116 = unnamed.nearRing;
        local_6 = _e116;
    } else {
        let _e118 = unnamed.farRing;
        local_6 = _e118;
    }
    let _e119 = local_6;
    let _e121 = gridSize_u0028_();
    return (_e119.xyz % _e121);
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_7: vec4<f32>;

    let _e113 = (*level_1);
    if (_e113 == 0u) {
        let _e116 = unnamed.stepLimit;
        local_7 = _e116;
    } else {
        let _e118 = unnamed.farStepLimit;
        local_7 = _e118;
    }
    let _e119 = local_7;
    return _e119;
}

fn levelOrigin_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_8: vec4<f32>;

    let _e113 = (*level_2);
    if (_e113 == 0u) {
        let _e116 = unnamed.originBias;
        local_8 = _e116;
    } else {
        let _e118 = unnamed.farOriginBias;
        local_8 = _e118;
    }
    let _e119 = local_8;
    return _e119;
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e112 = gridSize_u0028_();
    s_1 = _e112;
    let _e114 = s_1[0u];
    let _e116 = s_1[1u];
    let _e119 = s_1[2u];
    return ((_e114 * _e116) * _e119);
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_3: u32;
    var s_2: vec3<u32>;
    var p_5: vec3<u32>;
    var param_58: u32;
    var param_59: u32;
    var param_60: u32;

    let _e118 = (*slot_1);
    let _e119 = levelSize_u0028_();
    level_3 = (_e118 / _e119);
    let _e121 = gridSize_u0028_();
    s_2 = _e121;
    let _e122 = (*slot_1);
    let _e124 = s_2[0u];
    let _e126 = (*slot_1);
    let _e128 = s_2[0u];
    let _e131 = s_2[1u];
    let _e133 = (*slot_1);
    let _e135 = s_2[0u];
    let _e137 = s_2[1u];
    let _e141 = s_2[2u];
    p_5 = vec3<u32>((_e122 % _e124), ((_e126 / _e128) % _e131), ((_e133 / (_e135 * _e137)) % _e141));
    let _e144 = level_3;
    param_58 = _e144;
    let _e145 = levelOrigin_u0028_u1_u003b((&param_58));
    let _e147 = level_3;
    param_59 = _e147;
    let _e148 = levelStep_u0028_u1_u003b((&param_59));
    let _e150 = p_5;
    let _e151 = s_2;
    let _e153 = level_3;
    param_60 = _e153;
    let _e154 = ring_u0028_u1_u003b((&param_60));
    let _e156 = s_2;
    return (_e145.xyz + (_e148.xyz * vec3<f32>((((_e150 + _e151) - _e154) % _e156))));
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_3: vec3<u32>;
    var p_6: vec3<u32>;
    var param_61: u32;

    let _e116 = gridSize_u0028_();
    s_3 = _e116;
    let _e119 = unnamed.frame[3u];
    if (_e119 == 0u) {
        let _e122 = (*logical)[0u];
        let _e124 = s_3[0u];
        let _e126 = (*logical)[1u];
        let _e128 = s_3[1u];
        let _e130 = (*logical)[2u];
        return (_e122 + (_e124 * (_e126 + (_e128 * _e130))));
    }
    let _e135 = (*logical);
    let _e136 = (*level_4);
    param_61 = _e136;
    let _e137 = ring_u0028_u1_u003b((&param_61));
    let _e139 = s_3;
    p_6 = ((_e135 + _e137) % _e139);
    let _e141 = (*level_4);
    let _e142 = levelSize_u0028_();
    let _e145 = p_6[0u];
    let _e148 = s_3[0u];
    let _e150 = p_6[1u];
    let _e152 = s_3[1u];
    let _e154 = p_6[2u];
    return (((_e141 * _e142) + _e145) + (_e148 * (_e150 + (_e152 * _e154))));
}

fn inGrid_u0028_vi3_u003b(p_7: ptr<function, vec3<i32>>) -> bool {
    var phi_557_: bool;

    let _e112 = (*p_7);
    let _e114 = all((_e112 >= vec3<i32>(0i, 0i, 0i)));
    phi_557_ = _e114;
    if _e114 {
        let _e115 = (*p_7);
        let _e116 = gridSize_u0028_();
        phi_557_ = all((_e115 < bitcast<vec3<i32>>(_e116)));
    }
    let _e121 = phi_557_;
    return _e121;
}

fn cacheNeighbor_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b(index_5: ptr<function, u32>, level_5: ptr<function, u32>, logical_1: ptr<function, vec3<i32>>, slots: ptr<function, u32>) {
    var q_3: vec3<i32>;
    var param_62: vec3<i32>;
    var other: u32;
    var param_63: vec3<u32>;
    var param_64: u32;
    var meta_1: vec4<f32>;
    var param_65: u32;
    var phi_2353_: bool;

    let _e122 = (*logical_1);
    let _e123 = (*index_5);
    let _e126 = (*index_5);
    let _e130 = (*index_5);
    q_3 = ((_e122 + vec3<i32>(bitcast<i32>((_e123 % 3u)), bitcast<i32>(((_e126 / 3u) % 3u)), bitcast<i32>((_e130 / 9u)))) - vec3<i32>(1i, 1i, 1i));
    let _e136 = (*index_5);
    neighbor[_e136] = vec4<f32>(0f, 0f, 0f, 0f);
    let _e138 = q_3;
    param_62 = _e138;
    let _e139 = inGrid_u0028_vi3_u003b((&param_62));
    let _e140 = !(_e139);
    phi_2353_ = _e140;
    if !(_e140) {
        let _e144 = unnamed.frame[0u];
        phi_2353_ = (_e144 == 0u);
    }
    let _e147 = phi_2353_;
    if _e147 {
        return;
    }
    let _e148 = q_3;
    param_63 = bitcast<vec3<u32>>(_e148);
    let _e150 = (*level_5);
    param_64 = _e150;
    let _e151 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_63), (&param_64));
    other = _e151;
    let _e152 = other;
    let _e153 = (*slots);
    if (_e152 >= _e153) {
        return;
    }
    let _e155 = other;
    let _e160 = unnamed_3.atlas[((_e155 * 321u) + 320u)];
    meta_1 = _e160;
    let _e162 = meta_1[3u];
    if (_e162 > 0f) {
        let _e164 = (*index_5);
        let _e165 = other;
        param_65 = _e165;
        let _e166 = gridPosition_u0028_u1_u003b((&param_65));
        let _e167 = meta_1;
        let _e169 = (_e166 + _e167.xyz);
        neighbor[_e164] = vec4<f32>(_e169.x, _e169.y, _e169.z, 1f);
    }
    return;
}

fn before_u0028_vi3_u003b_vi3_u003b(a_2: ptr<function, vec3<i32>>, b_1: ptr<function, vec3<i32>>) -> bool {
    var local_9: bool;
    var local_10: bool;

    let _e116 = (*a_2)[0u];
    let _e118 = (*b_1)[0u];
    if (_e116 != _e118) {
        let _e121 = (*a_2)[0u];
        let _e123 = (*b_1)[0u];
        local_9 = (_e121 < _e123);
    } else {
        let _e126 = (*a_2)[1u];
        let _e128 = (*b_1)[1u];
        if (_e126 != _e128) {
            let _e131 = (*a_2)[1u];
            let _e133 = (*b_1)[1u];
            local_10 = (_e131 < _e133);
        } else {
            let _e136 = (*a_2)[2u];
            let _e138 = (*b_1)[2u];
            local_10 = (_e136 < _e138);
        }
        let _e140 = local_10;
        local_9 = _e140;
    }
    let _e141 = local_9;
    return _e141;
}

fn proposal_u0028_u1_u003b(slot_2: ptr<function, u32>) -> u32 {
    let _e112 = (*slot_2);
    return (28u + (2u * _e112));
}

fn witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b(level_6: ptr<function, u32>, cell_1: ptr<function, vec3<i32>>, slots_1: ptr<function, u32>) -> vec2<u32> {
    var first_1: u32;
    var count: u32;
    var cap: u32;
    var param_66: u32;
    var lo_1: u32;
    var hi_1: u32;
    var mid: u32;
    var param_67: vec3<i32>;
    var param_68: vec3<i32>;
    var start_3: u32;
    var end_1: u32;
    var phi_2060_: bool;
    var phi_2116_: bool;

    let _e125 = (*level_6);
    let _e129 = unnamed_2.rows[_e125][3u];
    first_1 = _e129;
    let _e130 = (*level_6);
    let _e134 = unnamed_2.rows[2i][_e130];
    count = _e134;
    cap = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows))));
    let _e139 = first_1;
    let _e140 = (*slots_1);
    param_66 = _e140;
    let _e141 = proposal_u0028_u1_u003b((&param_66));
    let _e143 = first_1;
    let _e144 = cap;
    let _e146 = ((_e139 < _e141) || (_e143 >= _e144));
    phi_2060_ = _e146;
    if !(_e146) {
        let _e148 = count;
        let _e149 = cap;
        let _e150 = first_1;
        phi_2060_ = (_e148 >= (_e149 - _e150));
    }
    let _e154 = phi_2060_;
    if _e154 {
        return vec2<u32>(0u, 0u);
    }
    lo_1 = 0u;
    let _e155 = count;
    hi_1 = _e155;
    loop {
        let _e156 = lo_1;
        let _e157 = hi_1;
        if (_e156 < _e157) {
            let _e159 = lo_1;
            let _e160 = hi_1;
            let _e161 = lo_1;
            mid = (_e159 + ((_e160 - _e161) / 2u));
            let _e165 = first_1;
            let _e166 = mid;
            let _e170 = unnamed_2.rows[(_e165 + _e166)];
            param_67 = bitcast<vec3<i32>>(_e170.xyz);
            let _e173 = (*cell_1);
            param_68 = _e173;
            let _e174 = before_u0028_vi3_u003b_vi3_u003b((&param_67), (&param_68));
            if _e174 {
                let _e175 = mid;
                lo_1 = (_e175 + 1u);
            } else {
                let _e177 = mid;
                hi_1 = _e177;
            }
            continue;
        } else {
            break;
        }
    }
    let _e178 = lo_1;
    let _e179 = count;
    let _e180 = (_e178 == _e179);
    phi_2116_ = _e180;
    if !(_e180) {
        let _e182 = first_1;
        let _e183 = lo_1;
        let _e187 = unnamed_2.rows[(_e182 + _e183)];
        let _e190 = (*cell_1);
        phi_2116_ = any((bitcast<vec3<i32>>(_e187.xyz) != _e190));
    }
    let _e194 = phi_2116_;
    if _e194 {
        return vec2<u32>(0u, 0u);
    }
    let _e195 = first_1;
    let _e196 = lo_1;
    let _e201 = unnamed_2.rows[(_e195 + _e196)][3u];
    start_3 = _e201;
    let _e202 = first_1;
    let _e203 = lo_1;
    let _e209 = unnamed_2.rows[((_e202 + _e203) + 1u)][3u];
    end_1 = _e209;
    let _e210 = start_3;
    let _e211 = first_1;
    let _e212 = count;
    let _e215 = end_1;
    let _e216 = cap;
    let _e219 = end_1;
    let _e220 = start_3;
    if (((_e210 <= (_e211 + _e212)) || (_e215 > _e216)) || (_e219 < _e220)) {
        return vec2<u32>(0u, 0u);
    }
    let _e223 = start_3;
    let _e224 = end_1;
    let _e225 = start_3;
    return vec2<u32>(_e223, min(((_e224 - _e225) / 2u), 48u));
}

fn placementDirection_u0028_u1_u003b(i_6: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var a_3: f32;

    let _e114 = (*i_6);
    z = (1f - (((2f * f32(_e114)) + 1f) / 32f));
    let _e120 = (*i_6);
    a_3 = (6.2831855f * fract((f32(_e120) * 0.618034f)));
    let _e125 = z;
    let _e126 = z;
    let _e130 = a_3;
    let _e132 = a_3;
    let _e135 = (vec2<f32>(cos(_e130), sin(_e132)) * sqrt((1f - (_e125 * _e126))));
    let _e136 = z;
    return vec3<f32>(_e135.x, _e135.y, _e136);
}

fn observe_u0028_vf3_u003b_u1_u003b(offset: ptr<function, vec3<f32>>, i_7: ptr<function, u32>) -> vec4<f32> {
    var d_4: vec3<f32>;
    var param_69: u32;
    var t_4: f32;
    var back_3: bool;
    var param_70: vec3<f32>;
    var param_71: vec3<f32>;
    var param_72: f32;
    var param_73: bool;
    var local_11: f32;

    let _e122 = (*i_7);
    param_69 = _e122;
    let _e123 = placementDirection_u0028_u1_u003b((&param_69));
    d_4 = _e123;
    let _e124 = anchor;
    let _e125 = (*offset);
    param_70 = (_e124 + _e125);
    let _e127 = d_4;
    param_71 = _e127;
    let _e128 = traceLimit;
    param_72 = _e128;
    let _e129 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_70), (&param_71), (&param_72), (&param_73));
    let _e130 = param_73;
    back_3 = _e130;
    t_4 = _e129;
    let _e131 = d_4;
    let _e132 = back_3;
    if _e132 {
        let _e133 = t_4;
        local_11 = -(_e133);
    } else {
        let _e135 = t_4;
        local_11 = _e135;
    }
    let _e136 = local_11;
    return vec4<f32>(_e131.x, _e131.y, _e131.z, _e136);
}

fn place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b(probe: ptr<function, u32>, level_7: ptr<function, u32>, slots_2: ptr<function, u32>, logical_2: ptr<function, vec3<i32>>, absolute: ptr<function, vec3<i32>>, old: ptr<function, vec3<f32>>, inset_2: ptr<function, f32>) {
    var at_1: u32;
    var param_74: u32;
    var lane: u32;
    var param_75: vec3<f32>;
    var param_76: u32;
    var cell_2: u32;
    var base: vec3<i32>;
    var param_77: u32;
    var param_78: vec3<i32>;
    var param_79: vec3<i32>;
    var local_12: vec2<u32>;
    var param_80: u32;
    var param_81: u32;
    var param_82: vec3<i32>;
    var param_83: u32;
    var param_84: u32;
    var param_85: u32;
    var param_86: vec3<i32>;
    var param_87: u32;
    var escape_1: vec3<f32>;
    var param_88: u32;
    var param_89: u32;
    var param_90: f32;
    var i_8: u32;
    var param_91: u32;
    var param_92: u32;
    var w_4: u32;
    var offset_1: vec3<f32>;
    var pt_2: vec3<f32>;
    var n: vec3<f32>;
    var gap: f32;
    var back_4: bool;
    var param_93: vec3<f32>;
    var param_94: vec3<f32>;
    var param_95: f32;
    var param_96: bool;
    var param_97: vec3<f32>;
    var k_4: u32;
    var test_1: bool;
    var param_98: u32;
    var param_99: vec3<f32>;
    var param_100: u32;
    var param_101: u32;
    var param_102: u32;
    var param_103: f32;
    var i_9: u32;
    var param_104: u32;
    var param_105: u32;
    var phi_2970_: bool;

    let _e166 = (*probe);
    param_74 = _e166;
    let _e167 = proposal_u0028_u1_u003b((&param_74));
    at_1 = _e167;
    let _e168 = gl_LocalInvocationIndex_1;
    lane = _e168;
    let _e169 = lane;
    if (_e169 == 0u) {
        atomicStore((&incomplete), 0u);
        let _e171 = (*old);
        offsets[0i] = _e171;
        offsets[1i] = vec3<f32>(0f, 0f, 0f);
    }
    let _e174 = lane;
    if (_e174 < 32u) {
        let _e176 = lane;
        let _e177 = (*old);
        param_75 = _e177;
        let _e178 = lane;
        param_76 = _e178;
        let _e179 = observe_u0028_vf3_u003b_u1_u003b((&param_75), (&param_76));
        observations[_e176] = _e179;
    } else {
        let _e181 = lane;
        if (_e181 < 40u) {
            let _e183 = lane;
            cell_2 = (_e183 - 32u);
            let _e185 = (*logical_2);
            let _e186 = cell_2;
            param_77 = _e186;
            let _e187 = corner_u0028_u1_u003b((&param_77));
            base = (_e185 - _e187);
            let _e189 = cell_2;
            let _e190 = base;
            param_78 = _e190;
            let _e191 = inGrid_u0028_vi3_u003b((&param_78));
            phi_2970_ = _e191;
            if _e191 {
                let _e192 = base;
                param_79 = (_e192 + vec3<i32>(1i, 1i, 1i));
                let _e194 = inGrid_u0028_vi3_u003b((&param_79));
                phi_2970_ = _e194;
            }
            let _e196 = phi_2970_;
            if _e196 {
                let _e197 = (*absolute);
                let _e198 = cell_2;
                param_80 = _e198;
                let _e199 = corner_u0028_u1_u003b((&param_80));
                let _e201 = (*level_7);
                param_81 = _e201;
                param_82 = (_e197 - _e199);
                let _e202 = (*slots_2);
                param_83 = _e202;
                let _e203 = witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b((&param_81), (&param_82), (&param_83));
                local_12 = _e203;
            } else {
                local_12 = vec2<u32>(0u, 0u);
            }
            let _e204 = local_12;
            ranges[_e189] = _e204;
        } else {
            let _e206 = lane;
            let _e208 = lane;
            if ((_e206 >= 64u) && (_e208 < 91u)) {
                let _e211 = lane;
                param_84 = (_e211 - 64u);
                let _e213 = (*level_7);
                param_85 = _e213;
                let _e214 = (*logical_2);
                param_86 = _e214;
                let _e215 = (*slots_2);
                param_87 = _e215;
                cacheNeighbor_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b((&param_84), (&param_85), (&param_86), (&param_87));
            }
        }
    }
    workgroupBarrier();
    let _e216 = lane;
    if (_e216 == 0u) {
        let _e218 = (*old);
        param_88 = 0u;
        param_89 = 0u;
        let _e219 = (*inset_2);
        param_90 = _e219;
        let _e220 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_88), (&param_89), (&param_90));
        escape_1 = (_e218 + _e220);
        let _e222 = escape_1;
        let _e223 = spacing;
        let _e227 = (*old);
        let _e228 = escape_1;
        offsets[2i] = select(_e228, _e227, vec3((length((_e222 / _e223)) >= 0.45f)));
    }
    workgroupBarrier();
    let _e232 = lane;
    i_8 = _e232;
    loop {
        let _e233 = i_8;
        if (_e233 < 384u) {
            let _e235 = i_8;
            param_91 = _e235;
            findRequired_u0028_u1_u003b((&param_91));
            continue;
        } else {
            break;
        }
        continuing {
            let _e236 = i_8;
            i_8 = (_e236 + 128u);
        }
    }
    workgroupBarrier();
    let _e238 = lane;
    if (_e238 == 0u) {
        findTargets_u0028_();
    }
    workgroupBarrier();
    let _e240 = choose;
    param_92 = _e240;
    let _e241 = ddgiUniform_u0028_u1_u003b((&param_92));
    if (_e241 != 0u) {
        let _e243 = lane;
        if (_e243 < 2u) {
            let _e245 = lane;
            let _e247 = target_[_e245];
            w_4 = _e247;
            let _e248 = (*old);
            offset_1 = _e248;
            let _e249 = w_4;
            if (_e249 != 0u) {
                let _e251 = w_4;
                let _e254 = unnamed_2.rows[_e251];
                pt_2 = bitcast<vec3<f32>>(_e254.xyz);
                let _e257 = w_4;
                let _e261 = unnamed_2.rows[(_e257 + 1u)];
                n = bitcast<vec3<f32>>(_e261.xyz);
                let _e264 = (*inset_2);
                let _e266 = pt_2;
                param_93 = _e266;
                let _e267 = n;
                param_94 = _e267;
                param_95 = (2f * _e264);
                let _e268 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_93), (&param_94), (&param_95), (&param_96));
                let _e269 = param_96;
                back_4 = _e269;
                gap = (_e268 * 0.5f);
                let _e271 = pt_2;
                let _e272 = n;
                let _e273 = gap;
                let _e276 = anchor;
                param_97 = ((_e271 + (_e272 * _e273)) - _e276);
                let _e278 = boundOffset_u0028_vf3_u003b((&param_97));
                offset_1 = _e278;
            }
            let _e279 = lane;
            let _e281 = offset_1;
            offsets[(3u + _e279)] = _e281;
        }
        workgroupBarrier();
        let _e283 = lane;
        k_4 = (1u + (_e283 / 32u));
        let _e286 = k_4;
        param_98 = _e286;
        let _e287 = duplicate_u0028_u1_u003b((&param_98));
        test_1 = !(_e287);
        let _e289 = test_1;
        if _e289 {
            let _e290 = lane;
            let _e291 = k_4;
            let _e292 = lane;
            let _e295 = offsets[_e291];
            param_99 = _e295;
            param_100 = (_e292 % 32u);
            let _e296 = observe_u0028_vf3_u003b_u1_u003b((&param_99), (&param_100));
            observations[_e290] = _e296;
        }
        workgroupBarrier();
        let _e298 = lane;
        if ((_e298 % 32u) == 0u) {
            let _e301 = test_1;
            if _e301 {
                let _e302 = k_4;
                param_101 = _e302;
                let _e303 = lane;
                param_102 = _e303;
                let _e304 = (*inset_2);
                param_103 = _e304;
                let _e305 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_101), (&param_102), (&param_103));
            } else {
                let _e306 = k_4;
                quality[_e306] = 0u;
            }
        }
        workgroupBarrier();
        let _e308 = lane;
        i_9 = _e308;
        loop {
            let _e309 = i_9;
            if (_e309 < 384u) {
                let _e311 = i_9;
                param_104 = _e311;
                score_u0028_u1_u003b((&param_104));
                continue;
            } else {
                break;
            }
            continuing {
                let _e312 = i_9;
                i_9 = (_e312 + 128u);
            }
        }
    }
    let _e314 = sdfUnknown;
    if _e314 {
        let _e315 = atomicOr((&incomplete), 1u);
    }
    workgroupBarrier();
    let _e316 = lane;
    let _e317 = writer;
    if (_e316 == _e317) {
        let _e319 = atomicLoad((&incomplete));
        if (_e319 != 0u) {
            let _e321 = at_1;
            unnamed_2.rows[_e321][3u] = 0u;
            let _e325 = at_1;
            unnamed_2.rows[(_e325 + 1u)][0u] = 1u;
        } else {
            let _e330 = choose;
            if (_e330 != 0u) {
                let _e332 = at_1;
                param_105 = _e332;
                commitBest_u0028_u1_u003b((&param_105));
            }
        }
    }
    return;
}

fn touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, v_7: ptr<function, vec3<f32>>) -> bool {
    let _e114 = anchor;
    let _e115 = (*center);
    let _e118 = (*u_2);
    let _e120 = (*v_7);
    let _e123 = spacing;
    return all((abs((_e114 - _e115)) <= ((abs(_e118) + abs(_e120)) + (_e123 * 2f))));
}

fn geometryChanged_u0028_() -> bool {
    var oldCount: u32;
    var i_10: u32;
    var at_2: u32;
    var p_8: Panel;
    var c_4: vec3<f32>;
    var u_3: vec3<f32>;
    var v_8: vec3<f32>;
    var param_106: vec3<f32>;
    var param_107: vec3<f32>;
    var param_108: vec3<f32>;
    var param_109: vec3<f32>;
    var param_110: vec3<f32>;
    var param_111: vec3<f32>;
    var phi_2242_: bool;
    var phi_2251_: bool;
    var phi_2260_: bool;
    var phi_2276_: bool;
    var phi_2298_: bool;
    var phi_2299_: bool;

    let _e127 = unnamed_2.rows[3i][0u];
    oldCount = min(_e127, 8u);
    i_10 = 0u;
    loop {
        let _e129 = i_10;
        let _e130 = panelCount_u0028_();
        let _e131 = oldCount;
        if (_e129 < max(_e130, _e131)) {
            let _e134 = i_10;
            at_2 = (4u + (3u * _e134));
            let _e137 = i_10;
            let _e140 = unnamed.panels[_e137];
            p_8.center = _e140.center;
            p_8.u = _e140.u;
            p_8.v = _e140.v;
            p_8.radiance = _e140.radiance;
            let _e149 = at_2;
            let _e152 = unnamed_2.rows[_e149];
            c_4 = bitcast<vec3<f32>>(_e152.xyz);
            let _e155 = at_2;
            let _e159 = unnamed_2.rows[(_e155 + 1u)];
            u_3 = bitcast<vec3<f32>>(_e159.xyz);
            let _e162 = at_2;
            let _e166 = unnamed_2.rows[(_e162 + 2u)];
            v_8 = bitcast<vec3<f32>>(_e166.xyz);
            let _e169 = i_10;
            let _e170 = panelCount_u0028_();
            let _e172 = i_10;
            let _e173 = oldCount;
            let _e175 = ((_e169 < _e170) && (_e172 < _e173));
            phi_2242_ = _e175;
            if _e175 {
                let _e177 = p_8.center;
                let _e179 = c_4;
                phi_2242_ = all((_e177.xyz == _e179));
            }
            let _e183 = phi_2242_;
            phi_2251_ = _e183;
            if _e183 {
                let _e185 = p_8.u;
                let _e187 = u_3;
                phi_2251_ = all((_e185.xyz == _e187));
            }
            let _e191 = phi_2251_;
            phi_2260_ = _e191;
            if _e191 {
                let _e193 = p_8.v;
                let _e195 = v_8;
                phi_2260_ = all((_e193.xyz == _e195));
            }
            let _e199 = phi_2260_;
            if _e199 {
                continue;
            }
            let _e200 = i_10;
            let _e201 = oldCount;
            let _e202 = (_e200 < _e201);
            phi_2276_ = _e202;
            if _e202 {
                let _e203 = c_4;
                param_106 = _e203;
                let _e204 = u_3;
                param_107 = _e204;
                let _e205 = v_8;
                param_108 = _e205;
                let _e206 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_106), (&param_107), (&param_108));
                phi_2276_ = _e206;
            }
            let _e208 = phi_2276_;
            phi_2299_ = _e208;
            if !(_e208) {
                let _e210 = i_10;
                let _e211 = panelCount_u0028_();
                let _e212 = (_e210 < _e211);
                phi_2298_ = _e212;
                if _e212 {
                    let _e214 = p_8.center;
                    param_109 = _e214.xyz;
                    let _e217 = p_8.u;
                    param_110 = _e217.xyz;
                    let _e220 = p_8.v;
                    param_111 = _e220.xyz;
                    let _e222 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_109), (&param_110), (&param_111));
                    phi_2298_ = _e222;
                }
                let _e224 = phi_2298_;
                phi_2299_ = _e224;
            }
            let _e226 = phi_2299_;
            if _e226 {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e227 = i_10;
            i_10 = (_e227 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn nanBits_u0028_vf4_u003b(v_9: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e112 = (*v_9);
    return ((bitcast<vec4<u32>>(_e112) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_10: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e112 = (*v_10);
    return ((bitcast<vec4<u32>>(_e112) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_112: vec4<f32>;
    var param_113: vec4<f32>;
    var param_114: vec4<f32>;
    var phi_489_: bool;
    var phi_496_: bool;
    var phi_505_: bool;
    var phi_514_: bool;
    var phi_524_: bool;

    let _e115 = unnamed.stepLimit;
    let _e117 = all((_e115 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_489_ = _e117;
    if _e117 {
        let _e119 = unnamed.stepLimit;
        param_112 = _e119;
        let _e120 = infiniteBits_u0028_vf4_u003b((&param_112));
        phi_489_ = !(any(_e120));
    }
    let _e124 = phi_489_;
    phi_496_ = _e124;
    if _e124 {
        let _e127 = unnamed.originBias[3u];
        phi_496_ = (_e127 > 0f);
    }
    let _e130 = phi_496_;
    phi_505_ = _e130;
    if _e130 {
        let _e132 = unnamed.originBias;
        param_113 = _e132;
        let _e133 = nanBits_u0028_vf4_u003b((&param_113));
        phi_505_ = !(any(_e133));
    }
    let _e137 = phi_505_;
    phi_514_ = _e137;
    if _e137 {
        let _e139 = unnamed.originBias;
        param_114 = _e139;
        let _e140 = infiniteBits_u0028_vf4_u003b((&param_114));
        phi_514_ = !(any(_e140));
    }
    let _e144 = phi_514_;
    phi_524_ = _e144;
    if _e144 {
        let _e147 = unnamed.stepLimit[3u];
        let _e150 = unnamed.originBias[3u];
        phi_524_ = (_e147 > (_e150 * 0.004f));
    }
    let _e154 = phi_524_;
    return _e154;
}

fn schedule_u0028_u1_u003b_u1_u003b_vi3_u003b(probe_1: ptr<function, u32>, slots_3: ptr<function, u32>, logical_3: ptr<function, vec3<i32>>) {
    var param_115: u32;
    var at_3: u32;
    var param_116: u32;
    var level_8: u32;
    var grid_1: vec4<f32>;
    var param_117: u32;
    var param_118: u32;
    var param_119: u32;
    var param_120: vec3<f32>;
    var param_121: vec3<f32>;
    var param_122: f32;
    var origin_1: vec3<f32>;
    var translation: vec3<f32>;
    var param_123: u32;
    var param_124: vec3<f32>;
    var absolute_1: vec3<i32>;
    var parity: u32;
    var border: u32;
    var k_5: u32;
    var fresh: bool;
    var activeState: u32;
    var old_1: vec3<f32>;
    var param_125: vec3<f32>;
    var phi_3204_: bool;
    var phi_3225_: bool;
    var phi_3237_: bool;
    var phi_3238_: bool;
    var phi_3269_: bool;
    var phi_3276_: bool;
    var phi_3283_: bool;
    var phi_3290_: bool;
    var phi_3323_: bool;
    var phi_3409_: bool;
    var phi_3410_: bool;
    var phi_3421_: bool;
    var phi_3426_: bool;
    var phi_3447_: bool;
    var phi_3477_: bool;
    var phi_3499_: bool;

    let _e137 = (*probe_1);
    let _e138 = (*slots_3);
    let _e139 = (_e137 >= _e138);
    phi_3204_ = _e139;
    if !(_e139) {
        let _e141 = (*slots_3);
        param_115 = _e141;
        let _e142 = proposal_u0028_u1_u003b((&param_115));
        phi_3204_ = (_e142 > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows)))));
    }
    let _e149 = phi_3204_;
    if _e149 {
        return;
    }
    let _e150 = (*probe_1);
    param_116 = _e150;
    let _e151 = proposal_u0028_u1_u003b((&param_116));
    at_3 = _e151;
    let _e152 = (*probe_1);
    let _e153 = levelSize_u0028_();
    level_8 = (_e152 / _e153);
    let _e155 = at_3;
    unnamed_2.rows[_e155][3u] = 0u;
    let _e159 = level_8;
    let _e160 = (_e159 > 1u);
    phi_3225_ = _e160;
    if !(_e160) {
        let _e162 = validGrid_u0028_();
        phi_3225_ = !(_e162);
    }
    let _e165 = phi_3225_;
    phi_3238_ = _e165;
    if !(_e165) {
        let _e169 = unnamed.frame[3u];
        let _e170 = (_e169 != 0u);
        phi_3237_ = _e170;
        if _e170 {
            let _e173 = unnamed.frame[1u];
            phi_3237_ = (_e173 == 0u);
        }
        let _e176 = phi_3237_;
        phi_3238_ = _e176;
    }
    let _e178 = phi_3238_;
    if _e178 {
        return;
    }
    let _e179 = level_8;
    param_117 = _e179;
    let _e180 = levelStep_u0028_u1_u003b((&param_117));
    grid_1 = _e180;
    let _e181 = grid_1;
    spacing = _e181.xyz;
    let _e184 = grid_1[3u];
    traceLimit = _e184;
    let _e185 = (*probe_1);
    param_118 = _e185;
    let _e186 = gridPosition_u0028_u1_u003b((&param_118));
    anchor = _e186;
    let _e187 = level_8;
    param_119 = _e187;
    let _e188 = levelOrigin_u0028_u1_u003b((&param_119));
    eps = (_e188.w * 0.004f);
    let _e191 = anchor;
    param_120 = _e191;
    let _e192 = finite3_u0028_vf3_u003b((&param_120));
    let _e193 = !(_e192);
    phi_3269_ = _e193;
    if !(_e193) {
        let _e195 = spacing;
        param_121 = _e195;
        let _e196 = finite3_u0028_vf3_u003b((&param_121));
        phi_3269_ = !(_e196);
    }
    let _e199 = phi_3269_;
    phi_3276_ = _e199;
    if !(_e199) {
        let _e201 = spacing;
        phi_3276_ = any((_e201 <= vec3<f32>(0f, 0f, 0f)));
    }
    let _e205 = phi_3276_;
    phi_3283_ = _e205;
    if !(_e205) {
        let _e207 = eps;
        phi_3283_ = !((_e207 > 0f));
    }
    let _e211 = phi_3283_;
    phi_3290_ = _e211;
    if !(_e211) {
        let _e213 = eps;
        param_122 = _e213;
        let _e214 = infiniteBits_u0028_f1_u003b((&param_122));
        phi_3290_ = _e214;
    }
    let _e216 = phi_3290_;
    if _e216 {
        return;
    }
    let _e217 = level_8;
    let _e220 = unnamed_2.rows[_e217];
    origin_1 = bitcast<vec3<f32>>(_e220.xyz);
    let _e223 = level_8;
    param_123 = _e223;
    let _e224 = levelOrigin_u0028_u1_u003b((&param_123));
    let _e226 = origin_1;
    let _e228 = spacing;
    translation = round(((_e224.xyz - _e226) / _e228));
    let _e231 = translation;
    param_124 = _e231;
    let _e232 = finite3_u0028_vf3_u003b((&param_124));
    let _e233 = !(_e232);
    phi_3323_ = _e233;
    if !(_e233) {
        let _e235 = translation;
        phi_3323_ = any((abs(_e235) > vec3<f32>(4194304f, 4194304f, 4194304f)));
    }
    let _e240 = phi_3323_;
    if _e240 {
        return;
    }
    let _e241 = translation;
    let _e243 = (*logical_3);
    absolute_1 = (vec3<i32>(_e241) + _e243);
    let _e246 = absolute_1[0u];
    let _e250 = absolute_1[1u];
    let _e256 = absolute_1[2u];
    parity = ((bitcast<u32>((_e246 & 1i)) + (2u * bitcast<u32>((_e250 & 1i)))) + (4u * bitcast<u32>((_e256 & 1i))));
    border = 0u;
    k_5 = 0u;
    loop {
        let _e261 = k_5;
        if (_e261 < 3u) {
            let _e263 = k_5;
            let _e265 = (*logical_3)[_e263];
            if (_e265 == 0i) {
                let _e267 = k_5;
                let _e271 = border;
                border = (_e271 | (1u << bitcast<u32>((2u * _e267))));
            }
            let _e273 = k_5;
            let _e275 = (*logical_3)[_e273];
            let _e276 = gridSize_u0028_();
            let _e277 = k_5;
            if (_e275 == (bitcast<i32>(select(select(_e276[0u], _e276[1u], (1u == _e277)), _e276[2u], (2u == _e277))) - 1i)) {
                let _e291 = k_5;
                let _e295 = border;
                border = (_e295 | (2u << bitcast<u32>((2u * _e291))));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e297 = k_5;
            k_5 = (_e297 + bitcast<u32>(1i));
        }
    }
    let _e302 = unnamed.frame[0u];
    fresh = (_e302 == 0u);
    let _e304 = fresh;
    phi_3410_ = _e304;
    if !(_e304) {
        let _e306 = (*probe_1);
        let _e311 = (_e306 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
        phi_3409_ = _e311;
        if _e311 {
            let _e312 = (*probe_1);
            let _e315 = unnamed.plan[_e312];
            phi_3409_ = ((_e315 & 2147483648u) != 0u);
        }
        let _e319 = phi_3409_;
        phi_3410_ = _e319;
    }
    let _e321 = phi_3410_;
    fresh = _e321;
    let _e322 = fresh;
    phi_3421_ = _e322;
    if !(_e322) {
        let _e324 = border;
        let _e325 = at_3;
        let _e330 = unnamed_2.rows[(_e325 + 1u)][1u];
        phi_3421_ = (_e324 != _e330);
    }
    let _e333 = phi_3421_;
    phi_3426_ = _e333;
    if !(_e333) {
        let _e335 = geometryChanged_u0028_();
        phi_3426_ = _e335;
    }
    let _e337 = phi_3426_;
    if _e337 {
        let _e338 = at_3;
        unnamed_2.rows[(_e338 + 1u)][0u] = 1u;
    }
    let _e343 = at_3;
    let _e345 = border;
    unnamed_2.rows[(_e343 + 1u)][1u] = _e345;
    let _e349 = fresh;
    let _e350 = !(_e349);
    phi_3447_ = _e350;
    if _e350 {
        let _e351 = (*probe_1);
        let _e357 = unnamed_3.atlas[((_e351 * 321u) + 320u)][3u];
        phi_3447_ = (_e357 > 0f);
    }
    let _e360 = phi_3447_;
    activeState = select(0u, 1u, _e360);
    let _e362 = activeState;
    let _e363 = at_3;
    let _e368 = unnamed_2.rows[(_e363 + 1u)][2u];
    if (_e362 != _e368) {
        let _e370 = at_3;
        unnamed_2.rows[_e370][3u] = 2u;
    }
    let _e374 = at_3;
    let _e376 = activeState;
    unnamed_2.rows[(_e374 + 1u)][2u] = _e376;
    let _e380 = parity;
    let _e383 = unnamed.frame[0u];
    let _e385 = (_e380 != (_e383 & 7u));
    phi_3477_ = _e385;
    if !(_e385) {
        let _e387 = at_3;
        let _e392 = unnamed_2.rows[(_e387 + 1u)][0u];
        phi_3477_ = (_e392 == 0u);
    }
    let _e395 = phi_3477_;
    if _e395 {
        return;
    }
    let _e396 = at_3;
    unnamed_2.rows[(_e396 + 1u)][0u] = 0u;
    let _e401 = (*probe_1);
    let _e406 = unnamed_3.atlas[((_e401 * 321u) + 320u)];
    old_1 = _e406.xyz;
    let _e408 = fresh;
    phi_3499_ = _e408;
    if !(_e408) {
        let _e410 = old_1;
        param_125 = _e410;
        let _e411 = finite3_u0028_vf3_u003b((&param_125));
        phi_3499_ = !(_e411);
    }
    let _e414 = phi_3499_;
    if _e414 {
        old_1 = vec3<f32>(0f, 0f, 0f);
    }
    let _e415 = (*logical_3);
    cellCoord = _e415;
    let _e416 = absolute_1;
    lattice = _e416;
    let _e417 = old_1;
    previousOffset = _e417;
    let _e418 = gl_LocalInvocationIndex_1;
    writer = _e418;
    let _e419 = (*probe_1);
    requested = (_e419 + 1u);
    return;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var depth: u32;
    var level_9: u32;
    var slots_4: u32;
    var lane_1: u32;
    var block: vec3<i32>;
    var logical_4: vec3<i32>;
    var param_126: u32;
    var param_127: vec3<i32>;
    var param_128: vec3<u32>;
    var param_129: u32;
    var param_130: u32;
    var param_131: u32;
    var param_132: vec3<i32>;
    var param_133: u32;
    var probe_2: u32;
    var param_134: u32;
    var param_135: u32;
    var param_136: u32;
    var param_137: u32;
    var param_138: u32;
    var param_139: u32;
    var param_140: u32;
    var param_141: u32;
    var param_142: vec3<i32>;
    var param_143: vec3<i32>;
    var param_144: vec3<f32>;
    var param_145: f32;
    var phi_3537_: bool;
    var phi_3538_: bool;

    sdfUnknown = false;
    let _e138 = gridSize_u0028_();
    depth = ((_e138.z + 1u) / 2u);
    let _e143 = gl_WorkGroupIDArg[2u];
    let _e144 = depth;
    level_9 = (_e143 / _e144);
    let _e146 = level_9;
    let _e147 = (_e146 > 1u);
    phi_3538_ = _e147;
    if !(_e147) {
        let _e149 = level_9;
        let _e150 = (_e149 != 0u);
        phi_3537_ = _e150;
        if _e150 {
            let _e153 = unnamed.frame[3u];
            phi_3537_ = (_e153 == 0u);
        }
        let _e156 = phi_3537_;
        phi_3538_ = _e156;
    }
    let _e158 = phi_3538_;
    if _e158 {
        return;
    }
    slots_4 = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e164 = gl_LocalInvocationIndex_1;
    lane_1 = _e164;
    let _e165 = lane_1;
    if (_e165 == 0u) {
        requested = 0u;
    }
    workgroupBarrier();
    let _e167 = lane_1;
    if (_e167 < 8u) {
        let _e169 = gl_WorkGroupIDArg;
        let _e171 = bitcast<vec2<i32>>(_e169.xy);
        let _e173 = gl_WorkGroupIDArg[2u];
        let _e174 = depth;
        block = vec3<i32>(_e171.x, _e171.y, bitcast<i32>((_e173 % _e174)));
        let _e180 = block;
        let _e183 = lane_1;
        param_126 = _e183;
        let _e184 = corner_u0028_u1_u003b((&param_126));
        logical_4 = ((vec3(2i) * _e180) + _e184);
        let _e186 = logical_4;
        param_127 = _e186;
        let _e187 = inGrid_u0028_vi3_u003b((&param_127));
        if _e187 {
            let _e188 = logical_4;
            param_128 = bitcast<vec3<u32>>(_e188);
            let _e190 = level_9;
            param_129 = _e190;
            let _e191 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_128), (&param_129));
            param_130 = _e191;
            let _e192 = slots_4;
            param_131 = _e192;
            let _e193 = logical_4;
            param_132 = _e193;
            schedule_u0028_u1_u003b_u1_u003b_vi3_u003b((&param_130), (&param_131), (&param_132));
        }
    }
    workgroupBarrier();
    let _e194 = requested;
    param_133 = _e194;
    let _e195 = ddgiUniform_u0028_u1_u003b((&param_133));
    if (_e195 == 0u) {
        return;
    }
    let _e197 = requested;
    probe_2 = (_e197 - 1u);
    let _e199 = level_9;
    param_134 = _e199;
    let _e200 = levelStep_u0028_u1_u003b((&param_134));
    spacing = _e200.xyz;
    let _e202 = level_9;
    param_135 = _e202;
    let _e203 = levelStep_u0028_u1_u003b((&param_135));
    traceLimit = _e203.w;
    let _e205 = probe_2;
    param_136 = _e205;
    let _e206 = gridPosition_u0028_u1_u003b((&param_136));
    anchor = _e206;
    let _e207 = level_9;
    param_137 = _e207;
    let _e208 = levelOrigin_u0028_u1_u003b((&param_137));
    eps = (_e208.w * 0.004f);
    let _e211 = level_9;
    param_138 = _e211;
    let _e212 = levelOrigin_u0028_u1_u003b((&param_138));
    let _e213 = probe_2;
    param_139 = _e213;
    let _e214 = level_9;
    param_140 = _e214;
    let _e215 = slots_4;
    param_141 = _e215;
    let _e216 = cellCoord;
    param_142 = _e216;
    let _e217 = lattice;
    param_143 = _e217;
    let _e218 = previousOffset;
    param_144 = _e218;
    param_145 = _e212.w;
    place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b((&param_139), (&param_140), (&param_141), (&param_142), (&param_143), (&param_144), (&param_145));
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    main_1(gl_WorkGroupID);
}
