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
var<uniform> unnamed: Frame;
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
    var phi_2860_: bool;
    var phi_2882_: bool;
    var phi_2896_: bool;
    var phi_2897_: bool;

    best = -1f;
    bestClear = false;
    let _e121 = offsets[0i];
    chosen = _e121;
    k = 0u;
    loop {
        let _e122 = k;
        if (_e122 < 5u) {
            let _e124 = k;
            let _e126 = quality[_e124];
            if ((_e126 & 1u) == 0u) {
                continue;
            }
            sum = 0f;
            c = 0u;
            loop {
                let _e129 = c;
                if (_e129 < 8u) {
                    i = 0u;
                    loop {
                        let _e131 = i;
                        let _e132 = c;
                        let _e135 = ranges[_e132][1u];
                        if (_e131 < _e135) {
                            let _e137 = c;
                            let _e139 = i;
                            index = ((48u * _e137) + _e139);
                            let _e141 = index;
                            let _e143 = seen[_e141];
                            let _e144 = k;
                            if ((_e143 & (1u << bitcast<u32>(_e144))) != 0u) {
                                let _e149 = index;
                                let _e151 = areaOf[_e149];
                                let _e152 = sum;
                                sum = (_e152 + _e151);
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e154 = i;
                            i = (_e154 + bitcast<u32>(1i));
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e157 = c;
                    c = (_e157 + bitcast<u32>(1i));
                }
            }
            let _e160 = k;
            let _e162 = quality[_e160];
            clear = ((_e162 & 2u) != 0u);
            let _e165 = best;
            let _e166 = (_e165 < 0f);
            phi_2860_ = _e166;
            if !(_e166) {
                let _e168 = clear;
                let _e169 = bestClear;
                phi_2860_ = (_e168 && !(_e169));
            }
            let _e173 = phi_2860_;
            better = _e173;
            let _e174 = clear;
            let _e175 = bestClear;
            if (_e174 == _e175) {
                let _e177 = sum;
                let _e178 = best;
                let _e179 = (_e177 > _e178);
                phi_2897_ = _e179;
                if !(_e179) {
                    let _e181 = sum;
                    let _e182 = best;
                    let _e183 = (_e181 == _e182);
                    phi_2882_ = _e183;
                    if _e183 {
                        let _e184 = chosen;
                        let _e186 = offsets[0i];
                        phi_2882_ = any((_e184 != _e186));
                    }
                    let _e190 = phi_2882_;
                    phi_2896_ = _e190;
                    if _e190 {
                        let _e191 = k;
                        let _e193 = offsets[_e191];
                        let _e194 = spacing;
                        let _e197 = chosen;
                        let _e198 = spacing;
                        phi_2896_ = (length((_e193 / _e194)) < length((_e197 / _e198)));
                    }
                    let _e203 = phi_2896_;
                    phi_2897_ = _e203;
                }
                let _e205 = phi_2897_;
                better = _e205;
            }
            let _e206 = better;
            if _e206 {
                let _e207 = sum;
                best = _e207;
                let _e208 = clear;
                bestClear = _e208;
                let _e209 = k;
                let _e211 = offsets[_e209];
                chosen = _e211;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e212 = k;
            k = (_e212 + bitcast<u32>(1i));
        }
    }
    let _e215 = chosen;
    let _e217 = offsets[0i];
    if any((_e215 != _e217)) {
        let _e220 = (*at);
        let _e221 = chosen;
        let _e222 = bitcast<vec3<u32>>(_e221);
        unnamed_2.rows[_e220] = vec4<u32>(_e222.x, _e222.y, _e222.z, 1u);
    }
    return;
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e114 = (*turn)[0u];
    if _e114 {
        let _e115 = (*v);
        local = _e115.yzx;
    } else {
        let _e118 = (*turn)[1u];
        if _e118 {
            let _e119 = (*v);
            local_1 = _e119.zxy;
        } else {
            let _e121 = (*v);
            local_1 = _e121;
        }
        let _e122 = local_1;
        local = _e122;
    }
    let _e123 = local;
    return _e123;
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
    var phi_684_: bool;
    var phi_685_: bool;

    let _e127 = (*a);
    let _e128 = (*p);
    param = (_e127 - _e128);
    let _e130 = (*turn_1);
    param_1 = _e130;
    let _e131 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e131;
    let _e132 = (*b);
    let _e133 = (*p);
    param_2 = (_e132 - _e133);
    let _e135 = (*turn_1);
    param_3 = _e135;
    let _e136 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e136;
    let _e137 = (*c_1);
    let _e138 = (*p);
    param_4 = (_e137 - _e138);
    let _e140 = (*turn_1);
    param_5 = _e140;
    let _e141 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c_1) = _e141;
    let _e142 = (*a);
    let _e144 = (*s);
    let _e146 = (*a)[2u];
    u = (_e142.xy - (_e144 * _e146));
    let _e149 = (*b);
    let _e151 = (*s);
    let _e153 = (*b)[2u];
    v_1 = (_e149.xy - (_e151 * _e153));
    let _e156 = (*c_1);
    let _e158 = (*s);
    let _e160 = (*c_1)[2u];
    w = (_e156.xy - (_e158 * _e160));
    let _e164 = v_1[0u];
    let _e166 = w[1u];
    let _e169 = v_1[1u];
    let _e171 = w[0u];
    let _e175 = w[0u];
    let _e177 = u[1u];
    let _e180 = w[1u];
    let _e182 = u[0u];
    let _e186 = u[0u];
    let _e188 = v_1[1u];
    let _e191 = u[1u];
    let _e193 = v_1[0u];
    bary = vec3<f32>(((_e164 * _e166) - (_e169 * _e171)), ((_e175 * _e177) - (_e180 * _e182)), ((_e186 * _e188) - (_e191 * _e193)));
    let _e198 = bary[0u];
    let _e200 = bary[1u];
    let _e203 = bary[2u];
    det = ((_e198 + _e200) + _e203);
    let _e205 = det;
    let _e206 = (_e205 == 0f);
    phi_685_ = _e206;
    if !(_e206) {
        let _e208 = bary;
        let _e210 = any((_e208 < vec3<f32>(0f, 0f, 0f)));
        phi_684_ = _e210;
        if _e210 {
            let _e211 = bary;
            phi_684_ = any((_e211 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e215 = phi_684_;
        phi_685_ = _e215;
    }
    let _e217 = phi_685_;
    if _e217 {
        return -1f;
    }
    let _e218 = bary;
    let _e220 = (*a)[2u];
    let _e222 = (*b)[2u];
    let _e224 = (*c_1)[2u];
    let _e227 = det;
    let _e228 = (*dz);
    return (dot(_e218, vec3<f32>(_e220, _e222, _e224)) / (_e227 * _e228));
}

fn infiniteBits_u0028_vf3_u003b(v_2: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e110 = (*v_2);
    return ((bitcast<vec3<u32>>(_e110) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e110 = (*v_3);
    return ((bitcast<vec3<u32>>(_e110) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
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
    var phi_1307_: bool;
    var phi_1385_: bool;
    var phi_1464_: bool;
    var phi_1511_: bool;

    let _e190 = (*limit);
    (*best_1) = _e190;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.scene))));
    let _e195 = size;
    if (_e195 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e197 = size;
    let _e201 = unnamed_1.scene[(_e197 - 1u)];
    footer = bitcast<vec4<u32>>(_e201);
    let _e204 = footer[0u];
    let _e205 = (_e204 == 0u);
    phi_741_ = _e205;
    if !(_e205) {
        let _e208 = footer[0u];
        phi_741_ = (_e208 > 64u);
    }
    let _e211 = phi_741_;
    phi_751_ = _e211;
    if !(_e211) {
        let _e213 = size;
        let _e215 = footer[0u];
        phi_751_ = (_e213 <= (4u * _e215));
    }
    let _e219 = phi_751_;
    phi_760_ = _e219;
    if !(_e219) {
        let _e222 = footer[1u];
        let _e223 = size;
        phi_760_ = (_e222 > (_e223 / 2u));
    }
    let _e227 = phi_760_;
    phi_768_ = _e227;
    if !(_e227) {
        let _e230 = footer[2u];
        phi_768_ = (_e230 != 826688595u);
    }
    let _e233 = phi_768_;
    if _e233 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e234 = size;
    let _e237 = footer[0u];
    table = ((_e234 - 1u) - (4u * _e237));
    instance = 0u;
    loop {
        let _e240 = instance;
        let _e242 = footer[0u];
        if (_e240 < _e242) {
            let _e244 = table;
            let _e245 = instance;
            row = (_e244 + (4u * _e245));
            let _e248 = row;
            let _e251 = unnamed_1.scene[_e248];
            h = bitcast<vec4<u32>>(_e251);
            let _e253 = row;
            let _e257 = unnamed_1.scene[(_e253 + 1u)];
            r0_ = _e257;
            let _e258 = row;
            let _e262 = unnamed_1.scene[(_e258 + 2u)];
            r1_ = _e262;
            let _e263 = row;
            let _e267 = unnamed_1.scene[(_e263 + 3u)];
            r2_ = _e267;
            let _e268 = r0_;
            if all((_e268.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e272 = r0_;
            let _e273 = _e272.xyz;
            let _e274 = r1_;
            let _e275 = _e274.xyz;
            let _e276 = r2_;
            let _e277 = _e276.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e273.x, _e273.y, _e273.z), vec3<f32>(_e275.x, _e275.y, _e275.z), vec3<f32>(_e277.x, _e277.y, _e277.z));
            let _e291 = (*origin);
            let _e292 = axes;
            let _e295 = r0_[3u];
            let _e297 = r1_[3u];
            let _e299 = r2_[3u];
            p_1 = ((_e291 * _e292) + vec3<f32>(_e295, _e297, _e299));
            let _e302 = (*direction);
            let _e303 = axes;
            d = (_e302 * _e303);
            let _e306 = h[0u];
            let _e307 = size;
            let _e309 = (_e306 >= (_e307 - 3u));
            phi_873_ = _e309;
            if !(_e309) {
                let _e312 = h[2u];
                let _e313 = size;
                phi_873_ = (_e312 >= _e313);
            }
            let _e316 = phi_873_;
            phi_881_ = _e316;
            if !(_e316) {
                let _e319 = h[3u];
                let _e320 = size;
                phi_881_ = (_e319 >= _e320);
            }
            let _e323 = phi_881_;
            phi_890_ = _e323;
            if !(_e323) {
                let _e326 = h[1u];
                let _e328 = footer[1u];
                phi_890_ = (_e326 >= _e328);
            }
            let _e331 = phi_890_;
            if _e331 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e333 = h[0u];
            let _e337 = unnamed_1.scene[(_e333 + 1u)];
            grid = _e337;
            let _e339 = h[0u];
            let _e343 = unnamed_1.scene[(_e339 + 2u)];
            dims = bitcast<vec4<u32>>(_e343);
            let _e346 = grid[3u];
            width = _e346;
            let _e347 = p_1;
            let _e348 = grid;
            let _e351 = width;
            start = ((_e347 - _e348.xyz) / vec3(_e351));
            let _e354 = width;
            let _e356 = !((_e354 > 0f));
            phi_929_ = _e356;
            if !(_e356) {
                let _e358 = start;
                param_6 = _e358;
                let _e359 = nanBits_u0028_vf3_u003b((&param_6));
                phi_929_ = any(_e359);
            }
            let _e362 = phi_929_;
            phi_937_ = _e362;
            if !(_e362) {
                let _e364 = start;
                param_7 = _e364;
                let _e365 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_937_ = any(_e365);
            }
            let _e368 = phi_937_;
            phi_945_ = _e368;
            if !(_e368) {
                let _e370 = d;
                param_8 = _e370;
                let _e371 = nanBits_u0028_vf3_u003b((&param_8));
                phi_945_ = any(_e371);
            }
            let _e374 = phi_945_;
            phi_953_ = _e374;
            if !(_e374) {
                let _e376 = d;
                param_9 = _e376;
                let _e377 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_953_ = any(_e377);
            }
            let _e380 = phi_953_;
            phi_962_ = _e380;
            if !(_e380) {
                let _e382 = dims;
                phi_962_ = any((_e382.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e387 = phi_962_;
            phi_972_ = _e387;
            if !(_e387) {
                let _e389 = dims;
                phi_972_ = any((_e389.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e394 = phi_972_;
            phi_984_ = _e394;
            if !(_e394) {
                let _e397 = dims[3u];
                let _e399 = footer[1u];
                let _e401 = h[1u];
                phi_984_ = (_e397 > (_e399 - _e401));
            }
            let _e405 = phi_984_;
            if _e405 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e406 = width;
            let _e408 = d;
            let _e409 = d;
            inv = (vec3(_e406) / select(_e408, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e409 == vec3<f32>(0f, 0f, 0f))));
            let _e413 = start;
            let _e415 = inv;
            nearT = (-(_e413) * _e415);
            let _e417 = dims;
            let _e420 = start;
            let _e422 = inv;
            farT = ((vec3<f32>(_e417.xyz) - _e420) * _e422);
            let _e424 = nearT;
            let _e425 = farT;
            first = min(_e424, _e425);
            let _e427 = nearT;
            let _e428 = farT;
            last = max(_e427, _e428);
            let _e430 = (*epsilon);
            let _e432 = first[0u];
            let _e434 = first[1u];
            let _e436 = first[2u];
            t = max(_e430, max(_e432, max(_e434, _e436)));
            let _e440 = (*best_1);
            let _e442 = last[0u];
            let _e444 = last[1u];
            let _e446 = last[2u];
            stop = min(_e440, min(_e442, min(_e444, _e446)));
            let _e450 = t;
            let _e451 = stop;
            if (_e450 >= _e451) {
                continue;
            }
            let _e453 = d;
            ad = abs(_e453);
            let _e456 = ad[0u];
            let _e458 = ad[1u];
            let _e459 = (_e456 > _e458);
            phi_1064_ = _e459;
            if _e459 {
                let _e461 = ad[0u];
                let _e463 = ad[2u];
                phi_1064_ = (_e461 > _e463);
            }
            let _e466 = phi_1064_;
            let _e468 = ad[1u];
            let _e470 = ad[0u];
            let _e471 = (_e468 >= _e470);
            phi_1077_ = _e471;
            if _e471 {
                let _e473 = ad[1u];
                let _e475 = ad[2u];
                phi_1077_ = (_e473 > _e475);
            }
            let _e478 = phi_1077_;
            turn_2 = vec2<bool>(_e466, _e478);
            let _e480 = d;
            param_10 = _e480;
            let _e481 = turn_2;
            param_11 = _e481;
            let _e482 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e482;
            let _e483 = aligned;
            let _e486 = aligned[2u];
            shear = (_e483.xy / vec2(_e486));
            let _e489 = d;
            let _e490 = d;
            norm2_ = dot(_e489, _e490);
            let _e493 = dims[0u];
            let _e496 = dims[1u];
            let _e499 = dims[2u];
            budget = (4u * (((4u + _e493) + _e496) + _e499));
            loop {
                let _e502 = t;
                let _e503 = stop;
                if (_e502 < _e503) {
                    let _e505 = budget;
                    budget = (_e505 - bitcast<u32>(1i));
                    if (_e505 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e509 = start;
                    let _e510 = d;
                    let _e511 = t;
                    let _e512 = width;
                    let _e516 = dims;
                    q = clamp((_e509 + (_e510 * (_e511 / _e512))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e516.xyz));
                    let _e520 = q;
                    param_12 = _e520;
                    let _e521 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e521) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e523 = q;
                    let _e524 = d;
                    lookup = (_e523 + (sign(_e524) * 0.0005f));
                    let _e528 = lookup;
                    let _e531 = dims;
                    cell = min(vec3<u32>(max(_e528, vec3<f32>(0f, 0f, 0f))), (_e531.xyz - vec3(1u)));
                    let _e537 = cell[0u];
                    let _e539 = dims[0u];
                    let _e541 = cell[1u];
                    let _e543 = dims[1u];
                    let _e545 = cell[2u];
                    index_1 = (_e537 + (_e539 * (_e541 + (_e543 * _e545))));
                    let _e551 = h[0u];
                    let _e553 = index_1;
                    slot = ((_e551 + 3u) + (_e553 / 2u));
                    let _e556 = slot;
                    let _e557 = size;
                    if (_e556 >= (_e557 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e560 = slot;
                    let _e563 = unnamed_1.scene[_e560];
                    pair = _e563;
                    let _e564 = index_1;
                    if ((_e564 & 1u) == 0u) {
                        let _e567 = pair;
                        local_2 = _e567.xy;
                    } else {
                        let _e569 = pair;
                        local_2 = _e569.zw;
                    }
                    let _e571 = local_2;
                    info = _e571;
                    let _e572 = q;
                    let _e573 = cell;
                    f = (_e572 - vec3<f32>(_e573));
                    let _e576 = f;
                    let _e579 = width;
                    off = ((_e576 - vec3(0.5f)) * _e579);
                    let _e582 = info[0u];
                    let _e584 = width;
                    radius = max(0f, (abs(_e582) - (0.001f * _e584)));
                    let _e588 = d;
                    let _e589 = off;
                    along = dot(_e588, _e589);
                    let _e591 = radius;
                    let _e592 = radius;
                    let _e594 = off;
                    let _e595 = off;
                    inside = ((_e591 * _e592) - dot(_e594, _e595));
                    let _e598 = inside;
                    if (_e598 > 0f) {
                        let _e600 = inside;
                        let _e601 = norm2_;
                        let _e603 = along;
                        let _e604 = along;
                        let _e608 = along;
                        let _e610 = norm2_;
                        local_3 = ((sqrt(((_e600 * _e601) + (_e603 * _e604))) - _e608) * (0.999995f / _e610));
                    } else {
                        local_3 = 0f;
                    }
                    let _e613 = local_3;
                    safe = _e613;
                    let _e614 = safe;
                    let _e615 = width;
                    if (_e614 > _e615) {
                        let _e617 = safe;
                        let _e618 = t;
                        t = (_e618 + _e617);
                        continue;
                    }
                    let _e621 = info[1u];
                    tagged = bitcast<u32>(_e621);
                    let _e623 = tagged;
                    begin = (_e623 & 2147483647u);
                    let _e625 = index_1;
                    if ((_e625 & 1u) == 0u) {
                        let _e629 = pair[3u];
                        local_4 = _e629;
                    } else {
                        let _e630 = slot;
                        let _e635 = unnamed_1.scene[(_e630 + 1u)][1u];
                        local_4 = _e635;
                    }
                    let _e636 = local_4;
                    end = (bitcast<u32>(_e636) & 2147483647u);
                    let _e639 = begin;
                    let _e640 = end;
                    let _e641 = (_e639 > _e640);
                    phi_1307_ = _e641;
                    if !(_e641) {
                        let _e643 = end;
                        let _e644 = size;
                        let _e646 = h[2u];
                        phi_1307_ = (_e643 > (4u * (_e644 - _e646)));
                    }
                    let _e651 = phi_1307_;
                    if _e651 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e652 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e652);
                    let _e654 = tagged;
                    let _e655 = begin;
                    if (_e654 != _e655) {
                        let _e657 = end;
                        let _e658 = begin;
                        if ((_e657 - _e658) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e661 = lookup;
                        let _e662 = cell;
                        child = min(vec3<u32>(max(((_e661 - vec3<f32>(_e662)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e669 = begin;
                        let _e671 = child[0u];
                        let _e674 = child[1u];
                        let _e678 = child[2u];
                        j = (((_e669 + _e671) + (4u * _e674)) + (16u * _e678));
                        let _e682 = h[2u];
                        let _e683 = j;
                        let _e686 = j;
                        let _e691 = unnamed_1.scene[(_e682 + (_e683 / 4u))][(_e686 % 4u)];
                        range = bitcast<u32>(_e691);
                        let _e693 = range;
                        lo = (_e693 & 65535u);
                        let _e695 = range;
                        hi = (_e695 >> bitcast<u32>(16u));
                        let _e698 = lo;
                        let _e700 = lo;
                        let _e701 = hi;
                        let _e703 = ((_e698 < 64u) || (_e700 > _e701));
                        phi_1385_ = _e703;
                        if !(_e703) {
                            let _e705 = hi;
                            let _e706 = end;
                            let _e707 = begin;
                            phi_1385_ = (_e705 > (_e706 - _e707));
                        }
                        let _e711 = phi_1385_;
                        if _e711 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e712 = begin;
                        let _e713 = hi;
                        end = (_e712 + _e713);
                        let _e715 = lo;
                        let _e716 = begin;
                        begin = (_e716 + _e715);
                        let _e718 = child;
                        let _e720 = boundary;
                        boundary = ((vec3<f32>(_e718) + _e720) * 0.25f);
                    }
                    let _e723 = boundary;
                    let _e724 = f;
                    let _e726 = inv;
                    let _e728 = d;
                    paths = select(((_e723 - _e724) * _e726), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e728 == vec3<f32>(0f, 0f, 0f)));
                    let _e731 = t;
                    let _e733 = paths[0u];
                    let _e735 = paths[1u];
                    let _e737 = paths[2u];
                    let _e742 = width;
                    exitT = ((_e731 + max(0f, min(_e733, min(_e735, _e737)))) + (_e742 * 0.00025f));
                    let _e745 = begin;
                    j_1 = _e745;
                    loop {
                        let _e746 = j_1;
                        let _e747 = end;
                        if (_e746 < _e747) {
                            let _e750 = h[2u];
                            let _e751 = j_1;
                            let _e754 = j_1;
                            let _e759 = unnamed_1.scene[(_e750 + (_e751 / 4u))][(_e754 % 4u)];
                            id = bitcast<u32>(_e759);
                            let _e761 = id;
                            let _e763 = dims[3u];
                            let _e764 = (_e761 >= _e763);
                            phi_1464_ = _e764;
                            if !(_e764) {
                                let _e766 = id;
                                let _e767 = size;
                                let _e769 = h[3u];
                                phi_1464_ = (_e766 >= ((_e767 - _e769) / 3u));
                            }
                            let _e774 = phi_1464_;
                            if _e774 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e776 = h[3u];
                            let _e777 = id;
                            a_1 = (_e776 + (3u * _e777));
                            let _e780 = a_1;
                            let _e781 = a_1;
                            let _e783 = a_1;
                            let _e785 = p_1;
                            param_13 = _e785;
                            let _e786 = turn_2;
                            param_14 = _e786;
                            let _e787 = shear;
                            param_15 = _e787;
                            let _e789 = aligned[2u];
                            param_16 = _e789;
                            let _e792 = unnamed_1.scene[_e780];
                            param_17 = _e792.xyz;
                            let _e796 = unnamed_1.scene[(_e781 + 1u)];
                            param_18 = _e796.xyz;
                            let _e800 = unnamed_1.scene[(_e783 + 2u)];
                            param_19 = _e800.xyz;
                            let _e802 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e802;
                            let _e803 = distance_;
                            let _e804 = (*epsilon);
                            let _e805 = (_e803 >= _e804);
                            phi_1511_ = _e805;
                            if _e805 {
                                let _e806 = distance_;
                                let _e807 = (*best_1);
                                phi_1511_ = (_e806 < _e807);
                            }
                            let _e810 = phi_1511_;
                            if _e810 {
                                let _e811 = (*anyHit);
                                if _e811 {
                                    let _e812 = j_1;
                                    end = _e812;
                                    let _e813 = t;
                                    stop = _e813;
                                    let _e815 = footer[0u];
                                    instance = _e815;
                                }
                                let _e816 = distance_;
                                (*best_1) = _e816;
                                let _e818 = h[1u];
                                let _e819 = id;
                                found = bitcast<i32>((_e818 + _e819));
                                let _e822 = axes;
                                sdfNormal = _e822;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e823 = j_1;
                            j_1 = (_e823 + bitcast<u32>(1i));
                        }
                    }
                    let _e826 = stop;
                    let _e827 = (*best_1);
                    stop = min(_e826, _e827);
                    let _e829 = exitT;
                    let _e830 = t;
                    let _e831 = safe;
                    t = max(_e829, (_e830 + _e831));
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
            let _e834 = instance;
            instance = (_e834 + bitcast<u32>(1i));
        }
    }
    let _e837 = found;
    return _e837;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_4: vec3<f32>;
    var normal: vec3<f32>;
    var denom: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_1619_: bool;

    let _e120 = (*light).u;
    u_1 = _e120.xyz;
    let _e123 = (*light).v;
    v_4 = _e123.xyz;
    let _e125 = u_1;
    let _e126 = v_4;
    normal = cross(_e125, _e126);
    let _e128 = normal;
    let _e129 = (*d_1);
    denom = dot(_e128, _e129);
    let _e131 = denom;
    if (_e131 == 0f) {
        let _e133 = (*limit_1);
        return _e133;
    }
    let _e134 = normal;
    let _e136 = (*light).center;
    let _e138 = (*p_2);
    let _e141 = denom;
    t_1 = (dot(_e134, (_e136.xyz - _e138)) / _e141);
    let _e143 = t_1;
    let _e146 = unnamed.originBias[3u];
    let _e149 = t_1;
    let _e150 = (*limit_1);
    if !(((_e143 > (_e146 * 0.004f)) && (_e149 < _e150))) {
        let _e154 = (*limit_1);
        return _e154;
    }
    let _e155 = (*p_2);
    let _e157 = (*light).center;
    let _e160 = t_1;
    let _e161 = (*d_1);
    q_1 = ((_e155 - _e157.xyz) + (_e161 * _e160));
    let _e164 = q_1;
    let _e165 = u_1;
    let _e168 = u_1;
    let _e169 = u_1;
    let _e171 = (abs(dot(_e164, _e165)) <= dot(_e168, _e169));
    phi_1619_ = _e171;
    if _e171 {
        let _e172 = q_1;
        let _e173 = v_4;
        let _e176 = v_4;
        let _e177 = v_4;
        phi_1619_ = (abs(dot(_e172, _e173)) <= dot(_e176, _e177));
    }
    let _e181 = phi_1619_;
    let _e182 = t_1;
    let _e183 = (*limit_1);
    return select(_e183, _e182, _e181);
}

fn panelCount_u0028_() -> u32 {
    let _e111 = unnamed.counts[3u];
    return min(_e111, 8u);
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e110 = (*x);
    return ((bitcast<u32>(_e110) & 2147483647u) == 2139095040u);
}

fn finite3_u0028_vf3_u003b(v_5: ptr<function, vec3<f32>>) -> bool {
    var param_20: vec3<f32>;
    var param_21: vec3<f32>;
    var phi_1637_: bool;

    let _e112 = (*v_5);
    param_20 = _e112;
    let _e113 = nanBits_u0028_vf3_u003b((&param_20));
    let _e115 = !(any(_e113));
    phi_1637_ = _e115;
    if _e115 {
        let _e116 = (*v_5);
        param_21 = _e116;
        let _e117 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_1637_ = !(any(_e117));
    }
    let _e121 = phi_1637_;
    return _e121;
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
    var phi_1651_: bool;
    var phi_1661_: bool;
    var phi_1668_: bool;
    var phi_1742_: bool;

    (*back) = false;
    let _e129 = (*p_3);
    param_22 = _e129;
    let _e130 = finite3_u0028_vf3_u003b((&param_22));
    let _e131 = !(_e130);
    phi_1651_ = _e131;
    if !(_e131) {
        let _e133 = (*d_2);
        param_23 = _e133;
        let _e134 = finite3_u0028_vf3_u003b((&param_23));
        phi_1651_ = !(_e134);
    }
    let _e137 = phi_1651_;
    phi_1661_ = _e137;
    if !(_e137) {
        let _e139 = (*limit_2);
        let _e140 = eps;
        phi_1661_ = !((_e139 > _e140));
    }
    let _e144 = phi_1661_;
    phi_1668_ = _e144;
    if !(_e144) {
        let _e146 = (*limit_2);
        param_24 = _e146;
        let _e147 = infiniteBits_u0028_f1_u003b((&param_24));
        phi_1668_ = _e147;
    }
    let _e149 = phi_1668_;
    if _e149 {
        let _e150 = (*limit_2);
        return _e150;
    }
    i_1 = 0u;
    loop {
        let _e151 = i_1;
        let _e152 = panelCount_u0028_();
        if (_e151 < _e152) {
            let _e154 = i_1;
            let _e157 = unnamed.panels[_e154];
            param_25.center = _e157.center;
            param_25.u = _e157.u;
            param_25.v = _e157.v;
            param_25.radiance = _e157.radiance;
            let _e166 = (*p_3);
            param_26 = _e166;
            let _e167 = (*d_2);
            param_27 = _e167;
            let _e168 = (*limit_2);
            param_28 = _e168;
            let _e169 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_25), (&param_26), (&param_27), (&param_28));
            (*limit_2) = _e169;
            continue;
        } else {
            break;
        }
        continuing {
            let _e170 = i_1;
            i_1 = (_e170 + bitcast<u32>(1i));
        }
    }
    let _e173 = (*limit_2);
    let _e174 = eps;
    if !((_e173 > _e174)) {
        let _e177 = (*limit_2);
        return _e177;
    }
    let _e178 = (*p_3);
    param_29 = _e178;
    let _e179 = (*d_2);
    param_30 = _e179;
    let _e180 = (*limit_2);
    param_31 = _e180;
    let _e181 = eps;
    param_32 = _e181;
    param_33 = false;
    let _e182 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_29), (&param_30), (&param_31), (&param_32), (&param_33), (&param_34));
    let _e183 = param_34;
    t_2 = _e183;
    id_1 = _e182;
    let _e184 = id_1;
    let _e185 = (_e184 >= 0i);
    phi_1742_ = _e185;
    if _e185 {
        let _e186 = sdfNormal;
        let _e187 = id_1;
        let _e192 = unnamed_1.scene[(2u * bitcast<u32>(_e187))];
        let _e195 = (*d_2);
        phi_1742_ = (dot((_e186 * _e192.xyz), _e195) > 0f);
    }
    let _e199 = phi_1742_;
    (*back) = _e199;
    let _e200 = t_2;
    return _e200;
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
    var phi_1774_: bool;

    let _e120 = (*offsetPos);
    let _e121 = (*point);
    delta = (_e120 - _e121);
    let _e123 = delta;
    let _e124 = (*normal_1);
    let _e126 = eps;
    if !((dot(_e123, _e124) > _e126)) {
        return false;
    }
    let _e129 = delta;
    distance_1 = length(_e129);
    let _e131 = distance_1;
    let _e132 = eps;
    let _e135 = !((_e131 > (2f * _e132)));
    phi_1774_ = _e135;
    if !(_e135) {
        let _e137 = distance_1;
        param_35 = _e137;
        let _e138 = infiniteBits_u0028_f1_u003b((&param_35));
        phi_1774_ = _e138;
    }
    let _e140 = phi_1774_;
    if _e140 {
        return false;
    }
    let _e141 = delta;
    let _e142 = distance_1;
    let _e145 = distance_1;
    let _e146 = eps;
    let _e148 = (*point);
    param_36 = _e148;
    param_37 = (_e141 / vec3(_e142));
    param_38 = (_e145 - _e146);
    let _e149 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_36), (&param_37), (&param_38), (&param_39));
    let _e150 = param_39;
    back_1 = _e150;
    let _e151 = distance_1;
    let _e152 = eps;
    return (_e149 >= (_e151 - _e152));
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
    var phi_2768_: bool;

    let _e118 = (*index_2);
    let _e120 = surface[_e118];
    w_1 = _e120;
    let _e121 = w_1;
    if (_e121 == 0u) {
        return;
    }
    let _e123 = w_1;
    let _e126 = unnamed_2.rows[_e123];
    pt = bitcast<vec3<f32>>(_e126.xyz);
    let _e129 = w_1;
    let _e133 = unnamed_2.rows[(_e129 + 1u)];
    normal_2 = bitcast<vec3<f32>>(_e133.xyz);
    let _e136 = (*index_2);
    let _e138 = seen[_e136];
    mask = _e138;
    k_1 = 1u;
    loop {
        let _e139 = k_1;
        if (_e139 < 5u) {
            let _e141 = k_1;
            let _e143 = quality[_e141];
            let _e145 = ((_e143 & 1u) != 0u);
            phi_2768_ = _e145;
            if _e145 {
                let _e146 = anchor;
                let _e147 = k_1;
                let _e149 = offsets[_e147];
                param_40 = (_e146 + _e149);
                let _e151 = pt;
                param_41 = _e151;
                let _e152 = normal_2;
                param_42 = _e152;
                let _e153 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_40), (&param_41), (&param_42));
                phi_2768_ = _e153;
            }
            let _e155 = phi_2768_;
            if _e155 {
                let _e156 = k_1;
                let _e159 = mask;
                mask = (_e159 | (1u << bitcast<u32>(_e156)));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e161 = k_1;
            k_1 = (_e161 + bitcast<u32>(1i));
        }
    }
    let _e164 = (*index_2);
    let _e165 = mask;
    seen[_e164] = _e165;
    return;
}

fn duplicate_u0028_u1_u003b(k_2: ptr<function, u32>) -> bool {
    var j_2: u32;

    j_2 = 0u;
    loop {
        let _e111 = j_2;
        let _e112 = (*k_2);
        if (_e111 < _e112) {
            let _e114 = (*k_2);
            let _e116 = offsets[_e114];
            let _e117 = j_2;
            let _e119 = offsets[_e117];
            if all((_e116 == _e119)) {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e122 = j_2;
            j_2 = (_e122 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn boundOffset_u0028_vf3_u003b(v_6: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e110 = (*v_6);
    let _e111 = (*v_6);
    let _e112 = spacing;
    return (_e110 * min(1f, (0.44999f / max(length((_e111 / _e112)), 0.000000000001f))));
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e111 = gl_LocalInvocationIndex_1;
    if (_e111 == 0u) {
        let _e113 = (*value);
        ddgiDecision = _e113;
    }
    let _e114 = workgroupUniformLoad(&ddgiDecision); result = _e114;
    let _e115 = result;
    return _e115;
}

fn findTargets_u0028_() {
    var best_2: f32;
    var second: f32;
    var c_2: u32;
    var i_2: u32;
    var index_3: u32;
    var w_2: u32;
    var area: f32;
    var phi_2683_: bool;

    let _e117 = quality[0i];
    choose = select(0u, 1u, (_e117 != 3u));
    target_[1i] = 0u;
    target_[0i] = 0u;
    best_2 = 0f;
    second = 0f;
    c_2 = 0u;
    loop {
        let _e122 = c_2;
        if (_e122 < 8u) {
            i_2 = 0u;
            loop {
                let _e124 = i_2;
                let _e125 = c_2;
                let _e128 = ranges[_e125][1u];
                if (_e124 < _e128) {
                    let _e130 = c_2;
                    let _e132 = i_2;
                    index_3 = ((48u * _e130) + _e132);
                    let _e134 = index_3;
                    let _e136 = surface[_e134];
                    w_2 = _e136;
                    let _e137 = w_2;
                    let _e138 = (_e137 == 0u);
                    phi_2683_ = _e138;
                    if !(_e138) {
                        let _e140 = index_3;
                        let _e142 = seen[_e140];
                        phi_2683_ = (_e142 != 0u);
                    }
                    let _e145 = phi_2683_;
                    if _e145 {
                        continue;
                    }
                    choose = 1u;
                    let _e146 = index_3;
                    let _e148 = areaOf[_e146];
                    area = _e148;
                    let _e149 = area;
                    let _e150 = best_2;
                    if (_e149 > _e150) {
                        let _e153 = target_[0i];
                        target_[1i] = _e153;
                        let _e155 = best_2;
                        second = _e155;
                        let _e156 = w_2;
                        target_[0i] = _e156;
                        let _e158 = area;
                        best_2 = _e158;
                    } else {
                        let _e159 = area;
                        let _e160 = second;
                        if (_e159 > _e160) {
                            let _e162 = w_2;
                            target_[1i] = _e162;
                            let _e164 = area;
                            second = _e164;
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e165 = i_2;
                    i_2 = (_e165 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e168 = c_2;
            c_2 = (_e168 + bitcast<u32>(1i));
        }
    }
    return;
}

fn corner_u0028_u1_u003b(i_3: ptr<function, u32>) -> vec3<i32> {
    let _e110 = (*i_3);
    let _e113 = (*i_3);
    let _e118 = (*i_3);
    return vec3<i32>(bitcast<i32>((_e110 & 1u)), bitcast<i32>(((_e113 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e118 >> bitcast<u32>(2u))));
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
    var phi_2594_: bool;
    var phi_2629_: bool;

    let _e126 = (*index_4);
    c_3 = (_e126 / 48u);
    let _e128 = (*index_4);
    i_4 = (_e128 % 48u);
    let _e130 = (*index_4);
    surface[_e130] = 0u;
    let _e132 = (*index_4);
    seen[_e132] = 0u;
    let _e134 = i_4;
    let _e135 = c_3;
    let _e138 = ranges[_e135][1u];
    if (_e134 >= _e138) {
        return;
    }
    let _e140 = c_3;
    let _e143 = ranges[_e140][0u];
    let _e144 = i_4;
    w_3 = (_e143 + (2u * _e144));
    let _e147 = w_3;
    let _e150 = unnamed_2.rows[_e147];
    pt_1 = bitcast<vec3<f32>>(_e150.xyz);
    let _e153 = w_3;
    let _e157 = unnamed_2.rows[(_e153 + 1u)];
    normal_3 = bitcast<vec3<f32>>(_e157.xyz);
    let _e162 = unnamed.frame[0u];
    if (_e162 != 0u) {
        j_3 = 0u;
        loop {
            let _e164 = j_3;
            if (_e164 < 8u) {
                let _e166 = j_3;
                let _e167 = c_3;
                if (_e166 == _e167) {
                    continue;
                }
                let _e169 = j_3;
                param_43 = _e169;
                let _e170 = corner_u0028_u1_u003b((&param_43));
                let _e172 = c_3;
                param_44 = _e172;
                let _e173 = corner_u0028_u1_u003b((&param_44));
                q_2 = ((vec3<i32>(1i, 1i, 1i) + _e170) - _e173);
                let _e176 = q_2[0u];
                let _e178 = q_2[1u];
                let _e182 = q_2[2u];
                let _e186 = neighbor[((_e176 + (3i * _e178)) + (9i * _e182))];
                meta_ = _e186;
                let _e188 = meta_[3u];
                let _e189 = (_e188 > 0f);
                phi_2594_ = _e189;
                if _e189 {
                    let _e190 = meta_;
                    param_45 = _e190.xyz;
                    let _e192 = pt_1;
                    param_46 = _e192;
                    let _e193 = normal_3;
                    param_47 = _e193;
                    let _e194 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_45), (&param_46), (&param_47));
                    phi_2594_ = _e194;
                }
                let _e196 = phi_2594_;
                if _e196 {
                    return;
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e197 = j_3;
                j_3 = (_e197 + bitcast<u32>(1i));
            }
        }
    }
    let _e200 = (*index_4);
    let _e201 = w_3;
    let _e205 = unnamed_2.rows[_e201][3u];
    areaOf[_e200] = bitcast<f32>(_e205);
    let _e208 = (*index_4);
    let _e209 = w_3;
    surface[_e208] = _e209;
    let _e212 = quality[0i];
    let _e214 = ((_e212 & 1u) != 0u);
    phi_2629_ = _e214;
    if _e214 {
        let _e215 = anchor;
        let _e217 = offsets[0i];
        param_48 = (_e215 + _e217);
        let _e219 = pt_1;
        param_49 = _e219;
        let _e220 = normal_3;
        param_50 = _e220;
        let _e221 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_48), (&param_49), (&param_50));
        phi_2629_ = _e221;
    }
    let _e223 = phi_2629_;
    if _e223 {
        let _e224 = (*index_4);
        seen[_e224] = 1u;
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
    var phi_1905_: bool;
    var phi_1906_: bool;
    var phi_1976_: bool;

    backs = 0u;
    nearBack = 1000000000000000000000000000000f;
    nearFront = 1000000000000000000000000000000f;
    farFront = 0f;
    backDir = vec3<f32>(0f, 0f, 0f);
    frontDir = vec3<f32>(0f, 0f, 0f);
    farDir = vec3<f32>(0f, 0f, 0f);
    let _e135 = traceLimit;
    limit_3 = _e135;
    nearby = false;
    i_5 = 0u;
    loop {
        let _e136 = i_5;
        if (_e136 < 32u) {
            let _e138 = (*start_1);
            let _e139 = i_5;
            let _e142 = observations[(_e138 + _e139)];
            hit = _e142;
            let _e143 = hit;
            d_3 = _e143.xyz;
            let _e146 = hit[3u];
            t_3 = abs(_e146);
            let _e149 = hit[3u];
            back_2 = (_e149 < 0f);
            let _e151 = back_2;
            if _e151 {
                let _e152 = backs;
                backs = (_e152 + bitcast<u32>(1i));
                let _e155 = t_3;
                let _e156 = nearBack;
                if (_e155 < _e156) {
                    let _e158 = t_3;
                    nearBack = _e158;
                    let _e159 = d_3;
                    backDir = _e159;
                }
            } else {
                let _e160 = nearby;
                phi_1906_ = _e160;
                if !(_e160) {
                    let _e162 = t_3;
                    let _e163 = limit_3;
                    let _e164 = (_e162 < _e163);
                    phi_1905_ = _e164;
                    if _e164 {
                        let _e165 = d_3;
                        let _e167 = t_3;
                        let _e169 = spacing;
                        phi_1905_ = all(((abs(_e165) * _e167) <= _e169));
                    }
                    let _e173 = phi_1905_;
                    phi_1906_ = _e173;
                }
                let _e175 = phi_1906_;
                nearby = _e175;
                let _e176 = t_3;
                let _e177 = nearFront;
                if (_e176 < _e177) {
                    let _e179 = t_3;
                    nearFront = _e179;
                    let _e180 = d_3;
                    frontDir = _e180;
                } else {
                    let _e181 = t_3;
                    let _e182 = farFront;
                    if (_e181 > _e182) {
                        let _e184 = t_3;
                        farFront = _e184;
                        let _e185 = d_3;
                        farDir = _e185;
                    }
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e186 = i_5;
            i_5 = (_e186 + bitcast<u32>(1i));
        }
    }
    let _e189 = nearFront;
    let _e190 = (*inset);
    if (_e189 < _e190) {
        let _e192 = frontDir;
        let _e194 = (*inset);
        let _e196 = (*p_4);
        param_51 = _e196;
        param_52 = -(_e192);
        param_53 = (2f * _e194);
        let _e197 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_51), (&param_52), (&param_53), (&param_54));
        let _e198 = param_54;
        unused = _e198;
        opposite = _e197;
        let _e199 = (*inset);
        let _e200 = nearFront;
        let _e201 = opposite;
        (*inset) = min(_e199, (0.5f * (_e200 + _e201)));
    }
    let _e205 = backs;
    inside_1 = (_e205 >= 8u);
    let _e207 = inside_1;
    if _e207 {
        let _e208 = backDir;
        let _e209 = nearBack;
        let _e210 = (*inset);
        local_5 = (_e208 * (_e209 + (0.5f * _e210)));
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e214 = local_5;
    escape = _e214;
    let _e215 = inside_1;
    let _e217 = nearFront;
    let _e218 = (*inset);
    let _e220 = (!(_e215) && (_e217 < _e218));
    phi_1976_ = _e220;
    if _e220 {
        let _e221 = frontDir;
        let _e222 = farDir;
        phi_1976_ = (dot(_e221, _e222) <= 0f);
    }
    let _e226 = phi_1976_;
    if _e226 {
        let _e227 = farDir;
        escape = _e227;
    }
    let _e228 = inside_1;
    let _e230 = nearby;
    let _e232 = nearFront;
    let _e233 = (*inset);
    let _e235 = escape;
    return Clearance((!(_e228) && _e230), (_e232 >= _e233), _e235);
}

fn assess_u0028_u1_u003b_u1_u003b_f1_u003b(k_3: ptr<function, u32>, start_2: ptr<function, u32>, inset_1: ptr<function, f32>) -> vec3<f32> {
    var test: Clearance;
    var param_55: vec3<f32>;
    var param_56: f32;
    var param_57: u32;

    let _e116 = anchor;
    let _e117 = (*k_3);
    let _e119 = offsets[_e117];
    param_55 = (_e116 + _e119);
    let _e121 = (*inset_1);
    param_56 = _e121;
    let _e122 = (*start_2);
    param_57 = _e122;
    let _e123 = inspect_u0028_vf3_u003b_f1_u003b_u1_u003b((&param_55), (&param_56), (&param_57));
    test = _e123;
    let _e124 = (*k_3);
    let _e126 = test.valid;
    let _e129 = test.clear;
    quality[_e124] = (select(0u, 1u, _e126) | (select(0u, 1u, _e129) << bitcast<u32>(1u)));
    let _e136 = test.escape;
    return _e136;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e110 = unnamed.counts;
    return clamp(_e110.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_6: vec4<u32>;

    let _e111 = (*level);
    if (_e111 == 0u) {
        let _e114 = unnamed.nearRing;
        local_6 = _e114;
    } else {
        let _e116 = unnamed.farRing;
        local_6 = _e116;
    }
    let _e117 = local_6;
    let _e119 = gridSize_u0028_();
    return (_e117.xyz % _e119);
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_7: vec4<f32>;

    let _e111 = (*level_1);
    if (_e111 == 0u) {
        let _e114 = unnamed.stepLimit;
        local_7 = _e114;
    } else {
        let _e116 = unnamed.farStepLimit;
        local_7 = _e116;
    }
    let _e117 = local_7;
    return _e117;
}

fn levelOrigin_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_8: vec4<f32>;

    let _e111 = (*level_2);
    if (_e111 == 0u) {
        let _e114 = unnamed.originBias;
        local_8 = _e114;
    } else {
        let _e116 = unnamed.farOriginBias;
        local_8 = _e116;
    }
    let _e117 = local_8;
    return _e117;
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e110 = gridSize_u0028_();
    s_1 = _e110;
    let _e112 = s_1[0u];
    let _e114 = s_1[1u];
    let _e117 = s_1[2u];
    return ((_e112 * _e114) * _e117);
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_3: u32;
    var s_2: vec3<u32>;
    var p_5: vec3<u32>;
    var param_58: u32;
    var param_59: u32;
    var param_60: u32;

    let _e116 = (*slot_1);
    let _e117 = levelSize_u0028_();
    level_3 = (_e116 / _e117);
    let _e119 = gridSize_u0028_();
    s_2 = _e119;
    let _e120 = (*slot_1);
    let _e122 = s_2[0u];
    let _e124 = (*slot_1);
    let _e126 = s_2[0u];
    let _e129 = s_2[1u];
    let _e131 = (*slot_1);
    let _e133 = s_2[0u];
    let _e135 = s_2[1u];
    let _e139 = s_2[2u];
    p_5 = vec3<u32>((_e120 % _e122), ((_e124 / _e126) % _e129), ((_e131 / (_e133 * _e135)) % _e139));
    let _e142 = level_3;
    param_58 = _e142;
    let _e143 = levelOrigin_u0028_u1_u003b((&param_58));
    let _e145 = level_3;
    param_59 = _e145;
    let _e146 = levelStep_u0028_u1_u003b((&param_59));
    let _e148 = p_5;
    let _e149 = s_2;
    let _e151 = level_3;
    param_60 = _e151;
    let _e152 = ring_u0028_u1_u003b((&param_60));
    let _e154 = s_2;
    return (_e143.xyz + (_e146.xyz * vec3<f32>((((_e148 + _e149) - _e152) % _e154))));
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_3: vec3<u32>;
    var p_6: vec3<u32>;
    var param_61: u32;

    let _e114 = gridSize_u0028_();
    s_3 = _e114;
    let _e117 = unnamed.frame[3u];
    if (_e117 == 0u) {
        let _e120 = (*logical)[0u];
        let _e122 = s_3[0u];
        let _e124 = (*logical)[1u];
        let _e126 = s_3[1u];
        let _e128 = (*logical)[2u];
        return (_e120 + (_e122 * (_e124 + (_e126 * _e128))));
    }
    let _e133 = (*logical);
    let _e134 = (*level_4);
    param_61 = _e134;
    let _e135 = ring_u0028_u1_u003b((&param_61));
    let _e137 = s_3;
    p_6 = ((_e133 + _e135) % _e137);
    let _e139 = (*level_4);
    let _e140 = levelSize_u0028_();
    let _e143 = p_6[0u];
    let _e146 = s_3[0u];
    let _e148 = p_6[1u];
    let _e150 = s_3[1u];
    let _e152 = p_6[2u];
    return (((_e139 * _e140) + _e143) + (_e146 * (_e148 + (_e150 * _e152))));
}

fn inGrid_u0028_vi3_u003b(p_7: ptr<function, vec3<i32>>) -> bool {
    var phi_556_: bool;

    let _e110 = (*p_7);
    let _e112 = all((_e110 >= vec3<i32>(0i, 0i, 0i)));
    phi_556_ = _e112;
    if _e112 {
        let _e113 = (*p_7);
        let _e114 = gridSize_u0028_();
        phi_556_ = all((_e113 < bitcast<vec3<i32>>(_e114)));
    }
    let _e119 = phi_556_;
    return _e119;
}

fn cacheNeighbor_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b(index_5: ptr<function, u32>, level_5: ptr<function, u32>, logical_1: ptr<function, vec3<i32>>, slots: ptr<function, u32>) {
    var q_3: vec3<i32>;
    var param_62: vec3<i32>;
    var other: u32;
    var param_63: vec3<u32>;
    var param_64: u32;
    var meta_1: vec4<f32>;
    var param_65: u32;
    var phi_2356_: bool;

    let _e120 = (*logical_1);
    let _e121 = (*index_5);
    let _e124 = (*index_5);
    let _e128 = (*index_5);
    q_3 = ((_e120 + vec3<i32>(bitcast<i32>((_e121 % 3u)), bitcast<i32>(((_e124 / 3u) % 3u)), bitcast<i32>((_e128 / 9u)))) - vec3<i32>(1i, 1i, 1i));
    let _e134 = (*index_5);
    neighbor[_e134] = vec4<f32>(0f, 0f, 0f, 0f);
    let _e136 = q_3;
    param_62 = _e136;
    let _e137 = inGrid_u0028_vi3_u003b((&param_62));
    let _e138 = !(_e137);
    phi_2356_ = _e138;
    if !(_e138) {
        let _e142 = unnamed.frame[0u];
        phi_2356_ = (_e142 == 0u);
    }
    let _e145 = phi_2356_;
    if _e145 {
        return;
    }
    let _e146 = q_3;
    param_63 = bitcast<vec3<u32>>(_e146);
    let _e148 = (*level_5);
    param_64 = _e148;
    let _e149 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_63), (&param_64));
    other = _e149;
    let _e150 = other;
    let _e151 = (*slots);
    if (_e150 >= _e151) {
        return;
    }
    let _e153 = other;
    let _e158 = unnamed_3.atlas[((_e153 * 321u) + 320u)];
    meta_1 = _e158;
    let _e160 = meta_1[3u];
    if (_e160 > 0f) {
        let _e162 = (*index_5);
        let _e163 = other;
        param_65 = _e163;
        let _e164 = gridPosition_u0028_u1_u003b((&param_65));
        let _e165 = meta_1;
        let _e167 = (_e164 + _e165.xyz);
        neighbor[_e162] = vec4<f32>(_e167.x, _e167.y, _e167.z, 1f);
    }
    return;
}

fn before_u0028_vi3_u003b_vi3_u003b(a_2: ptr<function, vec3<i32>>, b_1: ptr<function, vec3<i32>>) -> bool {
    var local_9: bool;
    var local_10: bool;

    let _e114 = (*a_2)[0u];
    let _e116 = (*b_1)[0u];
    if (_e114 != _e116) {
        let _e119 = (*a_2)[0u];
        let _e121 = (*b_1)[0u];
        local_9 = (_e119 < _e121);
    } else {
        let _e124 = (*a_2)[1u];
        let _e126 = (*b_1)[1u];
        if (_e124 != _e126) {
            let _e129 = (*a_2)[1u];
            let _e131 = (*b_1)[1u];
            local_10 = (_e129 < _e131);
        } else {
            let _e134 = (*a_2)[2u];
            let _e136 = (*b_1)[2u];
            local_10 = (_e134 < _e136);
        }
        let _e138 = local_10;
        local_9 = _e138;
    }
    let _e139 = local_9;
    return _e139;
}

fn proposal_u0028_u1_u003b(slot_2: ptr<function, u32>) -> u32 {
    let _e110 = (*slot_2);
    return (28u + (2u * _e110));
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
    var phi_2062_: bool;
    var phi_2119_: bool;

    let _e123 = (*level_6);
    let _e127 = unnamed_2.rows[_e123][3u];
    first_1 = _e127;
    let _e128 = (*level_6);
    let _e132 = unnamed_2.rows[2i][_e128];
    count = _e132;
    cap = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows))));
    let _e137 = first_1;
    let _e138 = (*slots_1);
    param_66 = _e138;
    let _e139 = proposal_u0028_u1_u003b((&param_66));
    let _e141 = first_1;
    let _e142 = cap;
    let _e144 = ((_e137 < _e139) || (_e141 >= _e142));
    phi_2062_ = _e144;
    if !(_e144) {
        let _e146 = count;
        let _e147 = cap;
        let _e148 = first_1;
        phi_2062_ = (_e146 >= (_e147 - _e148));
    }
    let _e152 = phi_2062_;
    if _e152 {
        return vec2<u32>(0u, 0u);
    }
    lo_1 = 0u;
    let _e153 = count;
    hi_1 = _e153;
    loop {
        let _e154 = lo_1;
        let _e155 = hi_1;
        if (_e154 < _e155) {
            let _e157 = lo_1;
            let _e158 = hi_1;
            let _e159 = lo_1;
            mid = (_e157 + ((_e158 - _e159) / 2u));
            let _e163 = first_1;
            let _e164 = mid;
            let _e168 = unnamed_2.rows[(_e163 + _e164)];
            param_67 = bitcast<vec3<i32>>(_e168.xyz);
            let _e171 = (*cell_1);
            param_68 = _e171;
            let _e172 = before_u0028_vi3_u003b_vi3_u003b((&param_67), (&param_68));
            if _e172 {
                let _e173 = mid;
                lo_1 = (_e173 + 1u);
            } else {
                let _e175 = mid;
                hi_1 = _e175;
            }
            continue;
        } else {
            break;
        }
    }
    let _e176 = lo_1;
    let _e177 = count;
    let _e178 = (_e176 == _e177);
    phi_2119_ = _e178;
    if !(_e178) {
        let _e180 = first_1;
        let _e181 = lo_1;
        let _e185 = unnamed_2.rows[(_e180 + _e181)];
        let _e188 = (*cell_1);
        phi_2119_ = any((bitcast<vec3<i32>>(_e185.xyz) != _e188));
    }
    let _e192 = phi_2119_;
    if _e192 {
        return vec2<u32>(0u, 0u);
    }
    let _e193 = first_1;
    let _e194 = lo_1;
    let _e199 = unnamed_2.rows[(_e193 + _e194)][3u];
    start_3 = _e199;
    let _e200 = first_1;
    let _e201 = lo_1;
    let _e207 = unnamed_2.rows[((_e200 + _e201) + 1u)][3u];
    end_1 = _e207;
    let _e208 = start_3;
    let _e209 = first_1;
    let _e210 = count;
    let _e213 = end_1;
    let _e214 = cap;
    let _e217 = end_1;
    let _e218 = start_3;
    if (((_e208 <= (_e209 + _e210)) || (_e213 > _e214)) || (_e217 < _e218)) {
        return vec2<u32>(0u, 0u);
    }
    let _e221 = start_3;
    let _e222 = end_1;
    let _e223 = start_3;
    return vec2<u32>(_e221, min(((_e222 - _e223) / 2u), 48u));
}

fn placementDirection_u0028_u1_u003b(i_6: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var a_3: f32;

    let _e112 = (*i_6);
    z = (1f - (((2f * f32(_e112)) + 1f) / 32f));
    let _e118 = (*i_6);
    a_3 = (6.2831855f * fract((f32(_e118) * 0.618034f)));
    let _e123 = z;
    let _e124 = z;
    let _e128 = a_3;
    let _e130 = a_3;
    let _e133 = (vec2<f32>(cos(_e128), sin(_e130)) * sqrt((1f - (_e123 * _e124))));
    let _e134 = z;
    return vec3<f32>(_e133.x, _e133.y, _e134);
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

    let _e120 = (*i_7);
    param_69 = _e120;
    let _e121 = placementDirection_u0028_u1_u003b((&param_69));
    d_4 = _e121;
    let _e122 = anchor;
    let _e123 = (*offset);
    param_70 = (_e122 + _e123);
    let _e125 = d_4;
    param_71 = _e125;
    let _e126 = traceLimit;
    param_72 = _e126;
    let _e127 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_70), (&param_71), (&param_72), (&param_73));
    let _e128 = param_73;
    back_3 = _e128;
    t_4 = _e127;
    let _e129 = d_4;
    let _e130 = back_3;
    if _e130 {
        let _e131 = t_4;
        local_11 = -(_e131);
    } else {
        let _e133 = t_4;
        local_11 = _e133;
    }
    let _e134 = local_11;
    return vec4<f32>(_e129.x, _e129.y, _e129.z, _e134);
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
    var phi_2973_: bool;

    let _e164 = (*probe);
    param_74 = _e164;
    let _e165 = proposal_u0028_u1_u003b((&param_74));
    at_1 = _e165;
    let _e166 = gl_LocalInvocationIndex_1;
    lane = _e166;
    let _e167 = lane;
    if (_e167 == 0u) {
        atomicStore((&incomplete), 0u);
        let _e169 = (*old);
        offsets[0i] = _e169;
        offsets[1i] = vec3<f32>(0f, 0f, 0f);
    }
    let _e172 = lane;
    if (_e172 < 32u) {
        let _e174 = lane;
        let _e175 = (*old);
        param_75 = _e175;
        let _e176 = lane;
        param_76 = _e176;
        let _e177 = observe_u0028_vf3_u003b_u1_u003b((&param_75), (&param_76));
        observations[_e174] = _e177;
    } else {
        let _e179 = lane;
        if (_e179 < 40u) {
            let _e181 = lane;
            cell_2 = (_e181 - 32u);
            let _e183 = (*logical_2);
            let _e184 = cell_2;
            param_77 = _e184;
            let _e185 = corner_u0028_u1_u003b((&param_77));
            base = (_e183 - _e185);
            let _e187 = cell_2;
            let _e188 = base;
            param_78 = _e188;
            let _e189 = inGrid_u0028_vi3_u003b((&param_78));
            phi_2973_ = _e189;
            if _e189 {
                let _e190 = base;
                param_79 = (_e190 + vec3<i32>(1i, 1i, 1i));
                let _e192 = inGrid_u0028_vi3_u003b((&param_79));
                phi_2973_ = _e192;
            }
            let _e194 = phi_2973_;
            if _e194 {
                let _e195 = (*absolute);
                let _e196 = cell_2;
                param_80 = _e196;
                let _e197 = corner_u0028_u1_u003b((&param_80));
                let _e199 = (*level_7);
                param_81 = _e199;
                param_82 = (_e195 - _e197);
                let _e200 = (*slots_2);
                param_83 = _e200;
                let _e201 = witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b((&param_81), (&param_82), (&param_83));
                local_12 = _e201;
            } else {
                local_12 = vec2<u32>(0u, 0u);
            }
            let _e202 = local_12;
            ranges[_e187] = _e202;
        } else {
            let _e204 = lane;
            let _e206 = lane;
            if ((_e204 >= 64u) && (_e206 < 91u)) {
                let _e209 = lane;
                param_84 = (_e209 - 64u);
                let _e211 = (*level_7);
                param_85 = _e211;
                let _e212 = (*logical_2);
                param_86 = _e212;
                let _e213 = (*slots_2);
                param_87 = _e213;
                cacheNeighbor_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b((&param_84), (&param_85), (&param_86), (&param_87));
            }
        }
    }
    workgroupBarrier();
    let _e214 = lane;
    if (_e214 == 0u) {
        let _e216 = (*old);
        param_88 = 0u;
        param_89 = 0u;
        let _e217 = (*inset_2);
        param_90 = _e217;
        let _e218 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_88), (&param_89), (&param_90));
        escape_1 = (_e216 + _e218);
        let _e220 = escape_1;
        let _e221 = spacing;
        let _e225 = (*old);
        let _e226 = escape_1;
        offsets[2i] = select(_e226, _e225, vec3((length((_e220 / _e221)) >= 0.45f)));
    }
    workgroupBarrier();
    let _e230 = lane;
    i_8 = _e230;
    loop {
        let _e231 = i_8;
        if (_e231 < 384u) {
            let _e233 = i_8;
            param_91 = _e233;
            findRequired_u0028_u1_u003b((&param_91));
            continue;
        } else {
            break;
        }
        continuing {
            let _e234 = i_8;
            i_8 = (_e234 + 128u);
        }
    }
    workgroupBarrier();
    let _e236 = lane;
    if (_e236 == 0u) {
        findTargets_u0028_();
    }
    workgroupBarrier();
    let _e238 = choose;
    param_92 = _e238;
    let _e239 = ddgiUniform_u0028_u1_u003b((&param_92));
    if (_e239 != 0u) {
        let _e241 = lane;
        if (_e241 < 2u) {
            let _e243 = lane;
            let _e245 = target_[_e243];
            w_4 = _e245;
            let _e246 = (*old);
            offset_1 = _e246;
            let _e247 = w_4;
            if (_e247 != 0u) {
                let _e249 = w_4;
                let _e252 = unnamed_2.rows[_e249];
                pt_2 = bitcast<vec3<f32>>(_e252.xyz);
                let _e255 = w_4;
                let _e259 = unnamed_2.rows[(_e255 + 1u)];
                n = bitcast<vec3<f32>>(_e259.xyz);
                let _e262 = (*inset_2);
                let _e264 = pt_2;
                param_93 = _e264;
                let _e265 = n;
                param_94 = _e265;
                param_95 = (2f * _e262);
                let _e266 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_93), (&param_94), (&param_95), (&param_96));
                let _e267 = param_96;
                back_4 = _e267;
                gap = (_e266 * 0.5f);
                let _e269 = pt_2;
                let _e270 = n;
                let _e271 = gap;
                let _e274 = anchor;
                param_97 = ((_e269 + (_e270 * _e271)) - _e274);
                let _e276 = boundOffset_u0028_vf3_u003b((&param_97));
                offset_1 = _e276;
            }
            let _e277 = lane;
            let _e279 = offset_1;
            offsets[(3u + _e277)] = _e279;
        }
        workgroupBarrier();
        let _e281 = lane;
        k_4 = (1u + (_e281 / 32u));
        let _e284 = k_4;
        param_98 = _e284;
        let _e285 = duplicate_u0028_u1_u003b((&param_98));
        test_1 = !(_e285);
        let _e287 = test_1;
        if _e287 {
            let _e288 = lane;
            let _e289 = k_4;
            let _e290 = lane;
            let _e293 = offsets[_e289];
            param_99 = _e293;
            param_100 = (_e290 % 32u);
            let _e294 = observe_u0028_vf3_u003b_u1_u003b((&param_99), (&param_100));
            observations[_e288] = _e294;
        }
        workgroupBarrier();
        let _e296 = lane;
        if ((_e296 % 32u) == 0u) {
            let _e299 = test_1;
            if _e299 {
                let _e300 = k_4;
                param_101 = _e300;
                let _e301 = lane;
                param_102 = _e301;
                let _e302 = (*inset_2);
                param_103 = _e302;
                let _e303 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_101), (&param_102), (&param_103));
            } else {
                let _e304 = k_4;
                quality[_e304] = 0u;
            }
        }
        workgroupBarrier();
        let _e306 = lane;
        i_9 = _e306;
        loop {
            let _e307 = i_9;
            if (_e307 < 384u) {
                let _e309 = i_9;
                param_104 = _e309;
                score_u0028_u1_u003b((&param_104));
                continue;
            } else {
                break;
            }
            continuing {
                let _e310 = i_9;
                i_9 = (_e310 + 128u);
            }
        }
    }
    let _e312 = sdfUnknown;
    if _e312 {
        let _e313 = atomicOr((&incomplete), 1u);
    }
    workgroupBarrier();
    let _e314 = lane;
    let _e315 = writer;
    if (_e314 == _e315) {
        let _e317 = atomicLoad((&incomplete));
        if (_e317 != 0u) {
            let _e319 = at_1;
            unnamed_2.rows[_e319][3u] = 0u;
            let _e323 = at_1;
            unnamed_2.rows[(_e323 + 1u)][0u] = 1u;
        } else {
            let _e328 = choose;
            if (_e328 != 0u) {
                let _e330 = at_1;
                param_105 = _e330;
                commitBest_u0028_u1_u003b((&param_105));
            }
        }
    }
    return;
}

fn touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, v_7: ptr<function, vec3<f32>>) -> bool {
    let _e112 = anchor;
    let _e113 = (*center);
    let _e116 = (*u_2);
    let _e118 = (*v_7);
    let _e121 = spacing;
    return all((abs((_e112 - _e113)) <= ((abs(_e116) + abs(_e118)) + (_e121 * 2f))));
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
    var phi_2245_: bool;
    var phi_2254_: bool;
    var phi_2263_: bool;
    var phi_2279_: bool;
    var phi_2301_: bool;
    var phi_2302_: bool;

    let _e125 = unnamed_2.rows[3i][0u];
    oldCount = min(_e125, 8u);
    i_10 = 0u;
    loop {
        let _e127 = i_10;
        let _e128 = panelCount_u0028_();
        let _e129 = oldCount;
        if (_e127 < max(_e128, _e129)) {
            let _e132 = i_10;
            at_2 = (4u + (3u * _e132));
            let _e135 = i_10;
            let _e138 = unnamed.panels[_e135];
            p_8.center = _e138.center;
            p_8.u = _e138.u;
            p_8.v = _e138.v;
            p_8.radiance = _e138.radiance;
            let _e147 = at_2;
            let _e150 = unnamed_2.rows[_e147];
            c_4 = bitcast<vec3<f32>>(_e150.xyz);
            let _e153 = at_2;
            let _e157 = unnamed_2.rows[(_e153 + 1u)];
            u_3 = bitcast<vec3<f32>>(_e157.xyz);
            let _e160 = at_2;
            let _e164 = unnamed_2.rows[(_e160 + 2u)];
            v_8 = bitcast<vec3<f32>>(_e164.xyz);
            let _e167 = i_10;
            let _e168 = panelCount_u0028_();
            let _e170 = i_10;
            let _e171 = oldCount;
            let _e173 = ((_e167 < _e168) && (_e170 < _e171));
            phi_2245_ = _e173;
            if _e173 {
                let _e175 = p_8.center;
                let _e177 = c_4;
                phi_2245_ = all((_e175.xyz == _e177));
            }
            let _e181 = phi_2245_;
            phi_2254_ = _e181;
            if _e181 {
                let _e183 = p_8.u;
                let _e185 = u_3;
                phi_2254_ = all((_e183.xyz == _e185));
            }
            let _e189 = phi_2254_;
            phi_2263_ = _e189;
            if _e189 {
                let _e191 = p_8.v;
                let _e193 = v_8;
                phi_2263_ = all((_e191.xyz == _e193));
            }
            let _e197 = phi_2263_;
            if _e197 {
                continue;
            }
            let _e198 = i_10;
            let _e199 = oldCount;
            let _e200 = (_e198 < _e199);
            phi_2279_ = _e200;
            if _e200 {
                let _e201 = c_4;
                param_106 = _e201;
                let _e202 = u_3;
                param_107 = _e202;
                let _e203 = v_8;
                param_108 = _e203;
                let _e204 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_106), (&param_107), (&param_108));
                phi_2279_ = _e204;
            }
            let _e206 = phi_2279_;
            phi_2302_ = _e206;
            if !(_e206) {
                let _e208 = i_10;
                let _e209 = panelCount_u0028_();
                let _e210 = (_e208 < _e209);
                phi_2301_ = _e210;
                if _e210 {
                    let _e212 = p_8.center;
                    param_109 = _e212.xyz;
                    let _e215 = p_8.u;
                    param_110 = _e215.xyz;
                    let _e218 = p_8.v;
                    param_111 = _e218.xyz;
                    let _e220 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_109), (&param_110), (&param_111));
                    phi_2301_ = _e220;
                }
                let _e222 = phi_2301_;
                phi_2302_ = _e222;
            }
            let _e224 = phi_2302_;
            if _e224 {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e225 = i_10;
            i_10 = (_e225 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn nanBits_u0028_vf4_u003b(v_9: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e110 = (*v_9);
    return ((bitcast<vec4<u32>>(_e110) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_10: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e110 = (*v_10);
    return ((bitcast<vec4<u32>>(_e110) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_112: vec4<f32>;
    var param_113: vec4<f32>;
    var param_114: vec4<f32>;
    var phi_488_: bool;
    var phi_495_: bool;
    var phi_504_: bool;
    var phi_513_: bool;
    var phi_523_: bool;

    let _e113 = unnamed.stepLimit;
    let _e115 = all((_e113 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_488_ = _e115;
    if _e115 {
        let _e117 = unnamed.stepLimit;
        param_112 = _e117;
        let _e118 = infiniteBits_u0028_vf4_u003b((&param_112));
        phi_488_ = !(any(_e118));
    }
    let _e122 = phi_488_;
    phi_495_ = _e122;
    if _e122 {
        let _e125 = unnamed.originBias[3u];
        phi_495_ = (_e125 > 0f);
    }
    let _e128 = phi_495_;
    phi_504_ = _e128;
    if _e128 {
        let _e130 = unnamed.originBias;
        param_113 = _e130;
        let _e131 = nanBits_u0028_vf4_u003b((&param_113));
        phi_504_ = !(any(_e131));
    }
    let _e135 = phi_504_;
    phi_513_ = _e135;
    if _e135 {
        let _e137 = unnamed.originBias;
        param_114 = _e137;
        let _e138 = infiniteBits_u0028_vf4_u003b((&param_114));
        phi_513_ = !(any(_e138));
    }
    let _e142 = phi_513_;
    phi_523_ = _e142;
    if _e142 {
        let _e145 = unnamed.stepLimit[3u];
        let _e148 = unnamed.originBias[3u];
        phi_523_ = (_e145 > (_e148 * 0.004f));
    }
    let _e152 = phi_523_;
    return _e152;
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
    var phi_3207_: bool;
    var phi_3228_: bool;
    var phi_3240_: bool;
    var phi_3241_: bool;
    var phi_3272_: bool;
    var phi_3279_: bool;
    var phi_3286_: bool;
    var phi_3293_: bool;
    var phi_3326_: bool;
    var phi_3404_: bool;
    var phi_3409_: bool;
    var phi_3430_: bool;
    var phi_3460_: bool;
    var phi_3482_: bool;

    let _e135 = (*probe_1);
    let _e136 = (*slots_3);
    let _e137 = (_e135 >= _e136);
    phi_3207_ = _e137;
    if !(_e137) {
        let _e139 = (*slots_3);
        param_115 = _e139;
        let _e140 = proposal_u0028_u1_u003b((&param_115));
        phi_3207_ = (_e140 > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows)))));
    }
    let _e147 = phi_3207_;
    if _e147 {
        return;
    }
    let _e148 = (*probe_1);
    param_116 = _e148;
    let _e149 = proposal_u0028_u1_u003b((&param_116));
    at_3 = _e149;
    let _e150 = (*probe_1);
    let _e151 = levelSize_u0028_();
    level_8 = (_e150 / _e151);
    let _e153 = at_3;
    unnamed_2.rows[_e153][3u] = 0u;
    let _e157 = level_8;
    let _e158 = (_e157 > 1u);
    phi_3228_ = _e158;
    if !(_e158) {
        let _e160 = validGrid_u0028_();
        phi_3228_ = !(_e160);
    }
    let _e163 = phi_3228_;
    phi_3241_ = _e163;
    if !(_e163) {
        let _e167 = unnamed.frame[3u];
        let _e168 = (_e167 != 0u);
        phi_3240_ = _e168;
        if _e168 {
            let _e171 = unnamed.frame[1u];
            phi_3240_ = (_e171 == 0u);
        }
        let _e174 = phi_3240_;
        phi_3241_ = _e174;
    }
    let _e176 = phi_3241_;
    if _e176 {
        return;
    }
    let _e177 = level_8;
    param_117 = _e177;
    let _e178 = levelStep_u0028_u1_u003b((&param_117));
    grid_1 = _e178;
    let _e179 = grid_1;
    spacing = _e179.xyz;
    let _e182 = grid_1[3u];
    traceLimit = _e182;
    let _e183 = (*probe_1);
    param_118 = _e183;
    let _e184 = gridPosition_u0028_u1_u003b((&param_118));
    anchor = _e184;
    let _e185 = level_8;
    param_119 = _e185;
    let _e186 = levelOrigin_u0028_u1_u003b((&param_119));
    eps = (_e186.w * 0.004f);
    let _e189 = anchor;
    param_120 = _e189;
    let _e190 = finite3_u0028_vf3_u003b((&param_120));
    let _e191 = !(_e190);
    phi_3272_ = _e191;
    if !(_e191) {
        let _e193 = spacing;
        param_121 = _e193;
        let _e194 = finite3_u0028_vf3_u003b((&param_121));
        phi_3272_ = !(_e194);
    }
    let _e197 = phi_3272_;
    phi_3279_ = _e197;
    if !(_e197) {
        let _e199 = spacing;
        phi_3279_ = any((_e199 <= vec3<f32>(0f, 0f, 0f)));
    }
    let _e203 = phi_3279_;
    phi_3286_ = _e203;
    if !(_e203) {
        let _e205 = eps;
        phi_3286_ = !((_e205 > 0f));
    }
    let _e209 = phi_3286_;
    phi_3293_ = _e209;
    if !(_e209) {
        let _e211 = eps;
        param_122 = _e211;
        let _e212 = infiniteBits_u0028_f1_u003b((&param_122));
        phi_3293_ = _e212;
    }
    let _e214 = phi_3293_;
    if _e214 {
        return;
    }
    let _e215 = level_8;
    let _e218 = unnamed_2.rows[_e215];
    origin_1 = bitcast<vec3<f32>>(_e218.xyz);
    let _e221 = level_8;
    param_123 = _e221;
    let _e222 = levelOrigin_u0028_u1_u003b((&param_123));
    let _e224 = origin_1;
    let _e226 = spacing;
    translation = round(((_e222.xyz - _e224) / _e226));
    let _e229 = translation;
    param_124 = _e229;
    let _e230 = finite3_u0028_vf3_u003b((&param_124));
    let _e231 = !(_e230);
    phi_3326_ = _e231;
    if !(_e231) {
        let _e233 = translation;
        phi_3326_ = any((abs(_e233) > vec3<f32>(4194304f, 4194304f, 4194304f)));
    }
    let _e238 = phi_3326_;
    if _e238 {
        return;
    }
    let _e239 = translation;
    let _e241 = (*logical_3);
    absolute_1 = (vec3<i32>(_e239) + _e241);
    let _e244 = absolute_1[0u];
    let _e248 = absolute_1[1u];
    let _e254 = absolute_1[2u];
    parity = ((bitcast<u32>((_e244 & 1i)) + (2u * bitcast<u32>((_e248 & 1i)))) + (4u * bitcast<u32>((_e254 & 1i))));
    border = 0u;
    k_5 = 0u;
    loop {
        let _e259 = k_5;
        if (_e259 < 3u) {
            let _e261 = k_5;
            let _e263 = (*logical_3)[_e261];
            if (_e263 == 0i) {
                let _e265 = k_5;
                let _e269 = border;
                border = (_e269 | (1u << bitcast<u32>((2u * _e265))));
            }
            let _e271 = k_5;
            let _e273 = (*logical_3)[_e271];
            let _e274 = gridSize_u0028_();
            let _e275 = k_5;
            if (_e273 == (bitcast<i32>(select(select(_e274[0u], _e274[1u], (1u == _e275)), _e274[2u], (2u == _e275))) - 1i)) {
                let _e289 = k_5;
                let _e293 = border;
                border = (_e293 | (2u << bitcast<u32>((2u * _e289))));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e295 = k_5;
            k_5 = (_e295 + bitcast<u32>(1i));
        }
    }
    let _e300 = unnamed.frame[0u];
    fresh = (_e300 == 0u);
    let _e302 = fresh;
    phi_3404_ = _e302;
    if !(_e302) {
        let _e304 = border;
        let _e305 = at_3;
        let _e310 = unnamed_2.rows[(_e305 + 1u)][1u];
        phi_3404_ = (_e304 != _e310);
    }
    let _e313 = phi_3404_;
    phi_3409_ = _e313;
    if !(_e313) {
        let _e315 = geometryChanged_u0028_();
        phi_3409_ = _e315;
    }
    let _e317 = phi_3409_;
    if _e317 {
        let _e318 = at_3;
        unnamed_2.rows[(_e318 + 1u)][0u] = 1u;
    }
    let _e323 = at_3;
    let _e325 = border;
    unnamed_2.rows[(_e323 + 1u)][1u] = _e325;
    let _e329 = fresh;
    let _e330 = !(_e329);
    phi_3430_ = _e330;
    if _e330 {
        let _e331 = (*probe_1);
        let _e337 = unnamed_3.atlas[((_e331 * 321u) + 320u)][3u];
        phi_3430_ = (_e337 > 0f);
    }
    let _e340 = phi_3430_;
    activeState = select(0u, 1u, _e340);
    let _e342 = activeState;
    let _e343 = at_3;
    let _e348 = unnamed_2.rows[(_e343 + 1u)][2u];
    if (_e342 != _e348) {
        let _e350 = at_3;
        unnamed_2.rows[_e350][3u] = 2u;
    }
    let _e354 = at_3;
    let _e356 = activeState;
    unnamed_2.rows[(_e354 + 1u)][2u] = _e356;
    let _e360 = parity;
    let _e363 = unnamed.frame[0u];
    let _e365 = (_e360 != (_e363 & 7u));
    phi_3460_ = _e365;
    if !(_e365) {
        let _e367 = at_3;
        let _e372 = unnamed_2.rows[(_e367 + 1u)][0u];
        phi_3460_ = (_e372 == 0u);
    }
    let _e375 = phi_3460_;
    if _e375 {
        return;
    }
    let _e376 = at_3;
    unnamed_2.rows[(_e376 + 1u)][0u] = 0u;
    let _e381 = (*probe_1);
    let _e386 = unnamed_3.atlas[((_e381 * 321u) + 320u)];
    old_1 = _e386.xyz;
    let _e388 = fresh;
    phi_3482_ = _e388;
    if !(_e388) {
        let _e390 = old_1;
        param_125 = _e390;
        let _e391 = finite3_u0028_vf3_u003b((&param_125));
        phi_3482_ = !(_e391);
    }
    let _e394 = phi_3482_;
    if _e394 {
        old_1 = vec3<f32>(0f, 0f, 0f);
    }
    let _e395 = (*logical_3);
    cellCoord = _e395;
    let _e396 = absolute_1;
    lattice = _e396;
    let _e397 = old_1;
    previousOffset = _e397;
    let _e398 = gl_LocalInvocationIndex_1;
    writer = _e398;
    let _e399 = (*probe_1);
    requested = (_e399 + 1u);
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
    var phi_3520_: bool;
    var phi_3521_: bool;

    sdfUnknown = false;
    let _e136 = gridSize_u0028_();
    depth = ((_e136.z + 1u) / 2u);
    let _e141 = gl_WorkGroupIDArg[2u];
    let _e142 = depth;
    level_9 = (_e141 / _e142);
    let _e144 = level_9;
    let _e145 = (_e144 > 1u);
    phi_3521_ = _e145;
    if !(_e145) {
        let _e147 = level_9;
        let _e148 = (_e147 != 0u);
        phi_3520_ = _e148;
        if _e148 {
            let _e151 = unnamed.frame[3u];
            phi_3520_ = (_e151 == 0u);
        }
        let _e154 = phi_3520_;
        phi_3521_ = _e154;
    }
    let _e156 = phi_3521_;
    if _e156 {
        return;
    }
    slots_4 = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e162 = gl_LocalInvocationIndex_1;
    lane_1 = _e162;
    let _e163 = lane_1;
    if (_e163 == 0u) {
        requested = 0u;
    }
    workgroupBarrier();
    let _e165 = lane_1;
    if (_e165 < 8u) {
        let _e167 = gl_WorkGroupIDArg;
        let _e169 = bitcast<vec2<i32>>(_e167.xy);
        let _e171 = gl_WorkGroupIDArg[2u];
        let _e172 = depth;
        block = vec3<i32>(_e169.x, _e169.y, bitcast<i32>((_e171 % _e172)));
        let _e178 = block;
        let _e181 = lane_1;
        param_126 = _e181;
        let _e182 = corner_u0028_u1_u003b((&param_126));
        logical_4 = ((vec3(2i) * _e178) + _e182);
        let _e184 = logical_4;
        param_127 = _e184;
        let _e185 = inGrid_u0028_vi3_u003b((&param_127));
        if _e185 {
            let _e186 = logical_4;
            param_128 = bitcast<vec3<u32>>(_e186);
            let _e188 = level_9;
            param_129 = _e188;
            let _e189 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_128), (&param_129));
            param_130 = _e189;
            let _e190 = slots_4;
            param_131 = _e190;
            let _e191 = logical_4;
            param_132 = _e191;
            schedule_u0028_u1_u003b_u1_u003b_vi3_u003b((&param_130), (&param_131), (&param_132));
        }
    }
    workgroupBarrier();
    let _e192 = requested;
    param_133 = _e192;
    let _e193 = ddgiUniform_u0028_u1_u003b((&param_133));
    if (_e193 == 0u) {
        return;
    }
    let _e195 = requested;
    probe_2 = (_e195 - 1u);
    let _e197 = level_9;
    param_134 = _e197;
    let _e198 = levelStep_u0028_u1_u003b((&param_134));
    spacing = _e198.xyz;
    let _e200 = level_9;
    param_135 = _e200;
    let _e201 = levelStep_u0028_u1_u003b((&param_135));
    traceLimit = _e201.w;
    let _e203 = probe_2;
    param_136 = _e203;
    let _e204 = gridPosition_u0028_u1_u003b((&param_136));
    anchor = _e204;
    let _e205 = level_9;
    param_137 = _e205;
    let _e206 = levelOrigin_u0028_u1_u003b((&param_137));
    eps = (_e206.w * 0.004f);
    let _e209 = level_9;
    param_138 = _e209;
    let _e210 = levelOrigin_u0028_u1_u003b((&param_138));
    let _e211 = probe_2;
    param_139 = _e211;
    let _e212 = level_9;
    param_140 = _e212;
    let _e213 = slots_4;
    param_141 = _e213;
    let _e214 = cellCoord;
    param_142 = _e214;
    let _e215 = lattice;
    param_143 = _e215;
    let _e216 = previousOffset;
    param_144 = _e216;
    param_145 = _e210.w;
    place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b((&param_139), (&param_140), (&param_141), (&param_142), (&param_143), (&param_144), (&param_145));
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    main_1(gl_WorkGroupID);
}
