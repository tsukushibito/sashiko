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
var<workgroup> offsets: array<vec3<f32>, 5>;
var<workgroup> quality: array<u32, 5>;
var<workgroup> surface: array<u32, 384>;
var<workgroup> seen: array<u32, 384>;
var<workgroup> ranges: array<vec2<u32>, 8>;
@group(0) @binding(2)
var<storage> unnamed_3: History;
var<workgroup> choose: u32;
var<workgroup> target_: array<u32, 2>;
var<workgroup> incomplete: atomic<u32>;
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
    var phi_2786_: bool;
    var phi_2808_: bool;
    var phi_2822_: bool;
    var phi_2823_: bool;

    best = -1f;
    bestClear = false;
    let _e116 = offsets[0i];
    chosen = _e116;
    k = 0u;
    loop {
        let _e117 = k;
        if (_e117 < 5u) {
            let _e119 = k;
            let _e121 = quality[_e119];
            if ((_e121 & 1u) == 0u) {
                continue;
            }
            sum = 0f;
            c = 0u;
            loop {
                let _e124 = c;
                if (_e124 < 8u) {
                    i = 0u;
                    loop {
                        let _e126 = i;
                        let _e127 = c;
                        let _e130 = ranges[_e127][1u];
                        if (_e126 < _e130) {
                            let _e132 = c;
                            let _e134 = i;
                            index = ((48u * _e132) + _e134);
                            let _e136 = index;
                            let _e138 = seen[_e136];
                            let _e139 = k;
                            if ((_e138 & (1u << bitcast<u32>(_e139))) != 0u) {
                                let _e144 = index;
                                let _e146 = surface[_e144];
                                let _e150 = unnamed_2.rows[_e146][3u];
                                let _e152 = sum;
                                sum = (_e152 + bitcast<f32>(_e150));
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
            phi_2786_ = _e166;
            if !(_e166) {
                let _e168 = clear;
                let _e169 = bestClear;
                phi_2786_ = (_e168 && !(_e169));
            }
            let _e173 = phi_2786_;
            better = _e173;
            let _e174 = clear;
            let _e175 = bestClear;
            if (_e174 == _e175) {
                let _e177 = sum;
                let _e178 = best;
                let _e179 = (_e177 > _e178);
                phi_2823_ = _e179;
                if !(_e179) {
                    let _e181 = sum;
                    let _e182 = best;
                    let _e183 = (_e181 == _e182);
                    phi_2808_ = _e183;
                    if _e183 {
                        let _e184 = chosen;
                        let _e186 = offsets[0i];
                        phi_2808_ = any((_e184 != _e186));
                    }
                    let _e190 = phi_2808_;
                    phi_2822_ = _e190;
                    if _e190 {
                        let _e191 = k;
                        let _e193 = offsets[_e191];
                        let _e194 = spacing;
                        let _e197 = chosen;
                        let _e198 = spacing;
                        phi_2822_ = (length((_e193 / _e194)) < length((_e197 / _e198)));
                    }
                    let _e203 = phi_2822_;
                    phi_2823_ = _e203;
                }
                let _e205 = phi_2823_;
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

    let _e109 = (*turn)[0u];
    if _e109 {
        let _e110 = (*v);
        local = _e110.yzx;
    } else {
        let _e113 = (*turn)[1u];
        if _e113 {
            let _e114 = (*v);
            local_1 = _e114.zxy;
        } else {
            let _e116 = (*v);
            local_1 = _e116;
        }
        let _e117 = local_1;
        local = _e117;
    }
    let _e118 = local;
    return _e118;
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
    var phi_682_: bool;
    var phi_683_: bool;

    let _e122 = (*a);
    let _e123 = (*p);
    param = (_e122 - _e123);
    let _e125 = (*turn_1);
    param_1 = _e125;
    let _e126 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e126;
    let _e127 = (*b);
    let _e128 = (*p);
    param_2 = (_e127 - _e128);
    let _e130 = (*turn_1);
    param_3 = _e130;
    let _e131 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e131;
    let _e132 = (*c_1);
    let _e133 = (*p);
    param_4 = (_e132 - _e133);
    let _e135 = (*turn_1);
    param_5 = _e135;
    let _e136 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c_1) = _e136;
    let _e137 = (*a);
    let _e139 = (*s);
    let _e141 = (*a)[2u];
    u = (_e137.xy - (_e139 * _e141));
    let _e144 = (*b);
    let _e146 = (*s);
    let _e148 = (*b)[2u];
    v_1 = (_e144.xy - (_e146 * _e148));
    let _e151 = (*c_1);
    let _e153 = (*s);
    let _e155 = (*c_1)[2u];
    w = (_e151.xy - (_e153 * _e155));
    let _e159 = v_1[0u];
    let _e161 = w[1u];
    let _e164 = v_1[1u];
    let _e166 = w[0u];
    let _e170 = w[0u];
    let _e172 = u[1u];
    let _e175 = w[1u];
    let _e177 = u[0u];
    let _e181 = u[0u];
    let _e183 = v_1[1u];
    let _e186 = u[1u];
    let _e188 = v_1[0u];
    bary = vec3<f32>(((_e159 * _e161) - (_e164 * _e166)), ((_e170 * _e172) - (_e175 * _e177)), ((_e181 * _e183) - (_e186 * _e188)));
    let _e193 = bary[0u];
    let _e195 = bary[1u];
    let _e198 = bary[2u];
    det = ((_e193 + _e195) + _e198);
    let _e200 = det;
    let _e201 = (_e200 == 0f);
    phi_683_ = _e201;
    if !(_e201) {
        let _e203 = bary;
        let _e205 = any((_e203 < vec3<f32>(0f, 0f, 0f)));
        phi_682_ = _e205;
        if _e205 {
            let _e206 = bary;
            phi_682_ = any((_e206 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e210 = phi_682_;
        phi_683_ = _e210;
    }
    let _e212 = phi_683_;
    if _e212 {
        return -1f;
    }
    let _e213 = bary;
    let _e215 = (*a)[2u];
    let _e217 = (*b)[2u];
    let _e219 = (*c_1)[2u];
    let _e222 = det;
    let _e223 = (*dz);
    return (dot(_e213, vec3<f32>(_e215, _e217, _e219)) / (_e222 * _e223));
}

fn infiniteBits_u0028_vf3_u003b(v_2: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e105 = (*v_2);
    return ((bitcast<vec3<u32>>(_e105) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e105 = (*v_3);
    return ((bitcast<vec3<u32>>(_e105) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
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
    var phi_738_: bool;
    var phi_748_: bool;
    var phi_757_: bool;
    var phi_765_: bool;
    var phi_870_: bool;
    var phi_878_: bool;
    var phi_887_: bool;
    var phi_926_: bool;
    var phi_934_: bool;
    var phi_942_: bool;
    var phi_950_: bool;
    var phi_959_: bool;
    var phi_969_: bool;
    var phi_981_: bool;
    var phi_1061_: bool;
    var phi_1074_: bool;
    var phi_1303_: bool;
    var phi_1381_: bool;
    var phi_1460_: bool;
    var phi_1507_: bool;

    let _e185 = (*limit);
    (*best_1) = _e185;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.scene))));
    let _e190 = size;
    if (_e190 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e192 = size;
    let _e196 = unnamed_1.scene[(_e192 - 1u)];
    footer = bitcast<vec4<u32>>(_e196);
    let _e199 = footer[0u];
    let _e200 = (_e199 == 0u);
    phi_738_ = _e200;
    if !(_e200) {
        let _e203 = footer[0u];
        phi_738_ = (_e203 > 64u);
    }
    let _e206 = phi_738_;
    phi_748_ = _e206;
    if !(_e206) {
        let _e208 = size;
        let _e210 = footer[0u];
        phi_748_ = (_e208 <= (4u * _e210));
    }
    let _e214 = phi_748_;
    phi_757_ = _e214;
    if !(_e214) {
        let _e217 = footer[1u];
        let _e218 = size;
        phi_757_ = (_e217 > (_e218 / 2u));
    }
    let _e222 = phi_757_;
    phi_765_ = _e222;
    if !(_e222) {
        let _e225 = footer[2u];
        phi_765_ = (_e225 != 826688595u);
    }
    let _e228 = phi_765_;
    if _e228 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e229 = size;
    let _e232 = footer[0u];
    table = ((_e229 - 1u) - (4u * _e232));
    instance = 0u;
    loop {
        let _e235 = instance;
        let _e237 = footer[0u];
        if (_e235 < _e237) {
            let _e239 = table;
            let _e240 = instance;
            row = (_e239 + (4u * _e240));
            let _e243 = row;
            let _e246 = unnamed_1.scene[_e243];
            h = bitcast<vec4<u32>>(_e246);
            let _e248 = row;
            let _e252 = unnamed_1.scene[(_e248 + 1u)];
            r0_ = _e252;
            let _e253 = row;
            let _e257 = unnamed_1.scene[(_e253 + 2u)];
            r1_ = _e257;
            let _e258 = row;
            let _e262 = unnamed_1.scene[(_e258 + 3u)];
            r2_ = _e262;
            let _e263 = r0_;
            if all((_e263.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e267 = r0_;
            let _e268 = _e267.xyz;
            let _e269 = r1_;
            let _e270 = _e269.xyz;
            let _e271 = r2_;
            let _e272 = _e271.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e268.x, _e268.y, _e268.z), vec3<f32>(_e270.x, _e270.y, _e270.z), vec3<f32>(_e272.x, _e272.y, _e272.z));
            let _e286 = (*origin);
            let _e287 = axes;
            let _e290 = r0_[3u];
            let _e292 = r1_[3u];
            let _e294 = r2_[3u];
            p_1 = ((_e286 * _e287) + vec3<f32>(_e290, _e292, _e294));
            let _e297 = (*direction);
            let _e298 = axes;
            d = (_e297 * _e298);
            let _e301 = h[0u];
            let _e302 = size;
            let _e304 = (_e301 >= (_e302 - 3u));
            phi_870_ = _e304;
            if !(_e304) {
                let _e307 = h[2u];
                let _e308 = size;
                phi_870_ = (_e307 >= _e308);
            }
            let _e311 = phi_870_;
            phi_878_ = _e311;
            if !(_e311) {
                let _e314 = h[3u];
                let _e315 = size;
                phi_878_ = (_e314 >= _e315);
            }
            let _e318 = phi_878_;
            phi_887_ = _e318;
            if !(_e318) {
                let _e321 = h[1u];
                let _e323 = footer[1u];
                phi_887_ = (_e321 >= _e323);
            }
            let _e326 = phi_887_;
            if _e326 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e328 = h[0u];
            let _e332 = unnamed_1.scene[(_e328 + 1u)];
            grid = _e332;
            let _e334 = h[0u];
            let _e338 = unnamed_1.scene[(_e334 + 2u)];
            dims = bitcast<vec4<u32>>(_e338);
            let _e341 = grid[3u];
            width = _e341;
            let _e342 = p_1;
            let _e343 = grid;
            let _e346 = width;
            start = ((_e342 - _e343.xyz) / vec3(_e346));
            let _e349 = width;
            let _e351 = !((_e349 > 0f));
            phi_926_ = _e351;
            if !(_e351) {
                let _e353 = start;
                param_6 = _e353;
                let _e354 = nanBits_u0028_vf3_u003b((&param_6));
                phi_926_ = any(_e354);
            }
            let _e357 = phi_926_;
            phi_934_ = _e357;
            if !(_e357) {
                let _e359 = start;
                param_7 = _e359;
                let _e360 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_934_ = any(_e360);
            }
            let _e363 = phi_934_;
            phi_942_ = _e363;
            if !(_e363) {
                let _e365 = d;
                param_8 = _e365;
                let _e366 = nanBits_u0028_vf3_u003b((&param_8));
                phi_942_ = any(_e366);
            }
            let _e369 = phi_942_;
            phi_950_ = _e369;
            if !(_e369) {
                let _e371 = d;
                param_9 = _e371;
                let _e372 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_950_ = any(_e372);
            }
            let _e375 = phi_950_;
            phi_959_ = _e375;
            if !(_e375) {
                let _e377 = dims;
                phi_959_ = any((_e377.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e382 = phi_959_;
            phi_969_ = _e382;
            if !(_e382) {
                let _e384 = dims;
                phi_969_ = any((_e384.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e389 = phi_969_;
            phi_981_ = _e389;
            if !(_e389) {
                let _e392 = dims[3u];
                let _e394 = footer[1u];
                let _e396 = h[1u];
                phi_981_ = (_e392 > (_e394 - _e396));
            }
            let _e400 = phi_981_;
            if _e400 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e401 = width;
            let _e403 = d;
            let _e404 = d;
            inv = (vec3(_e401) / select(_e403, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e404 == vec3<f32>(0f, 0f, 0f))));
            let _e408 = start;
            let _e410 = inv;
            nearT = (-(_e408) * _e410);
            let _e412 = dims;
            let _e415 = start;
            let _e417 = inv;
            farT = ((vec3<f32>(_e412.xyz) - _e415) * _e417);
            let _e419 = nearT;
            let _e420 = farT;
            first = min(_e419, _e420);
            let _e422 = nearT;
            let _e423 = farT;
            last = max(_e422, _e423);
            let _e425 = (*epsilon);
            let _e427 = first[0u];
            let _e429 = first[1u];
            let _e431 = first[2u];
            t = max(_e425, max(_e427, max(_e429, _e431)));
            let _e435 = (*best_1);
            let _e437 = last[0u];
            let _e439 = last[1u];
            let _e441 = last[2u];
            stop = min(_e435, min(_e437, min(_e439, _e441)));
            let _e445 = t;
            let _e446 = stop;
            if (_e445 >= _e446) {
                continue;
            }
            let _e448 = d;
            ad = abs(_e448);
            let _e451 = ad[0u];
            let _e453 = ad[1u];
            let _e454 = (_e451 > _e453);
            phi_1061_ = _e454;
            if _e454 {
                let _e456 = ad[0u];
                let _e458 = ad[2u];
                phi_1061_ = (_e456 > _e458);
            }
            let _e461 = phi_1061_;
            let _e463 = ad[1u];
            let _e465 = ad[0u];
            let _e466 = (_e463 >= _e465);
            phi_1074_ = _e466;
            if _e466 {
                let _e468 = ad[1u];
                let _e470 = ad[2u];
                phi_1074_ = (_e468 > _e470);
            }
            let _e473 = phi_1074_;
            turn_2 = vec2<bool>(_e461, _e473);
            let _e475 = d;
            param_10 = _e475;
            let _e476 = turn_2;
            param_11 = _e476;
            let _e477 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e477;
            let _e478 = aligned;
            let _e481 = aligned[2u];
            shear = (_e478.xy / vec2(_e481));
            let _e484 = d;
            let _e485 = d;
            norm2_ = dot(_e484, _e485);
            let _e488 = dims[0u];
            let _e491 = dims[1u];
            let _e494 = dims[2u];
            budget = (4u * (((4u + _e488) + _e491) + _e494));
            loop {
                let _e497 = t;
                let _e498 = stop;
                if (_e497 < _e498) {
                    let _e500 = budget;
                    budget = (_e500 - bitcast<u32>(1i));
                    if (_e500 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e504 = start;
                    let _e505 = d;
                    let _e506 = t;
                    let _e507 = width;
                    let _e511 = dims;
                    q = clamp((_e504 + (_e505 * (_e506 / _e507))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e511.xyz));
                    let _e515 = q;
                    param_12 = _e515;
                    let _e516 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e516) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e518 = q;
                    let _e519 = d;
                    lookup = (_e518 + (sign(_e519) * 0.0005f));
                    let _e523 = lookup;
                    let _e526 = dims;
                    cell = min(vec3<u32>(max(_e523, vec3<f32>(0f, 0f, 0f))), (_e526.xyz - vec3(1u)));
                    let _e532 = cell[0u];
                    let _e534 = dims[0u];
                    let _e536 = cell[1u];
                    let _e538 = dims[1u];
                    let _e540 = cell[2u];
                    index_1 = (_e532 + (_e534 * (_e536 + (_e538 * _e540))));
                    let _e546 = h[0u];
                    let _e548 = index_1;
                    slot = ((_e546 + 3u) + (_e548 / 2u));
                    let _e551 = slot;
                    let _e552 = size;
                    if (_e551 >= (_e552 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e555 = slot;
                    let _e558 = unnamed_1.scene[_e555];
                    pair = _e558;
                    let _e559 = index_1;
                    if ((_e559 & 1u) == 0u) {
                        let _e562 = pair;
                        local_2 = _e562.xy;
                    } else {
                        let _e564 = pair;
                        local_2 = _e564.zw;
                    }
                    let _e566 = local_2;
                    info = _e566;
                    let _e567 = q;
                    let _e568 = cell;
                    f = (_e567 - vec3<f32>(_e568));
                    let _e571 = f;
                    let _e574 = width;
                    off = ((_e571 - vec3(0.5f)) * _e574);
                    let _e577 = info[0u];
                    let _e579 = width;
                    radius = max(0f, (abs(_e577) - (0.001f * _e579)));
                    let _e583 = d;
                    let _e584 = off;
                    along = dot(_e583, _e584);
                    let _e586 = radius;
                    let _e587 = radius;
                    let _e589 = off;
                    let _e590 = off;
                    inside = ((_e586 * _e587) - dot(_e589, _e590));
                    let _e593 = inside;
                    if (_e593 > 0f) {
                        let _e595 = inside;
                        let _e596 = norm2_;
                        let _e598 = along;
                        let _e599 = along;
                        let _e603 = along;
                        let _e605 = norm2_;
                        local_3 = ((sqrt(((_e595 * _e596) + (_e598 * _e599))) - _e603) * (0.999995f / _e605));
                    } else {
                        local_3 = 0f;
                    }
                    let _e608 = local_3;
                    safe = _e608;
                    let _e609 = safe;
                    let _e610 = width;
                    if (_e609 > _e610) {
                        let _e612 = safe;
                        let _e613 = t;
                        t = (_e613 + _e612);
                        continue;
                    }
                    let _e616 = info[1u];
                    tagged = bitcast<u32>(_e616);
                    let _e618 = tagged;
                    begin = (_e618 & 2147483647u);
                    let _e620 = index_1;
                    if ((_e620 & 1u) == 0u) {
                        let _e624 = pair[3u];
                        local_4 = _e624;
                    } else {
                        let _e625 = slot;
                        let _e630 = unnamed_1.scene[(_e625 + 1u)][1u];
                        local_4 = _e630;
                    }
                    let _e631 = local_4;
                    end = (bitcast<u32>(_e631) & 2147483647u);
                    let _e634 = begin;
                    let _e635 = end;
                    let _e636 = (_e634 > _e635);
                    phi_1303_ = _e636;
                    if !(_e636) {
                        let _e638 = end;
                        let _e639 = size;
                        let _e641 = h[2u];
                        phi_1303_ = (_e638 > (4u * (_e639 - _e641)));
                    }
                    let _e646 = phi_1303_;
                    if _e646 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e647 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e647);
                    let _e649 = tagged;
                    let _e650 = begin;
                    if (_e649 != _e650) {
                        let _e652 = end;
                        let _e653 = begin;
                        if ((_e652 - _e653) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e656 = lookup;
                        let _e657 = cell;
                        child = min(vec3<u32>(max(((_e656 - vec3<f32>(_e657)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e664 = begin;
                        let _e666 = child[0u];
                        let _e669 = child[1u];
                        let _e673 = child[2u];
                        j = (((_e664 + _e666) + (4u * _e669)) + (16u * _e673));
                        let _e677 = h[2u];
                        let _e678 = j;
                        let _e681 = j;
                        let _e686 = unnamed_1.scene[(_e677 + (_e678 / 4u))][(_e681 % 4u)];
                        range = bitcast<u32>(_e686);
                        let _e688 = range;
                        lo = (_e688 & 65535u);
                        let _e690 = range;
                        hi = (_e690 >> bitcast<u32>(16u));
                        let _e693 = lo;
                        let _e695 = lo;
                        let _e696 = hi;
                        let _e698 = ((_e693 < 64u) || (_e695 > _e696));
                        phi_1381_ = _e698;
                        if !(_e698) {
                            let _e700 = hi;
                            let _e701 = end;
                            let _e702 = begin;
                            phi_1381_ = (_e700 > (_e701 - _e702));
                        }
                        let _e706 = phi_1381_;
                        if _e706 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e707 = begin;
                        let _e708 = hi;
                        end = (_e707 + _e708);
                        let _e710 = lo;
                        let _e711 = begin;
                        begin = (_e711 + _e710);
                        let _e713 = child;
                        let _e715 = boundary;
                        boundary = ((vec3<f32>(_e713) + _e715) * 0.25f);
                    }
                    let _e718 = boundary;
                    let _e719 = f;
                    let _e721 = inv;
                    let _e723 = d;
                    paths = select(((_e718 - _e719) * _e721), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e723 == vec3<f32>(0f, 0f, 0f)));
                    let _e726 = t;
                    let _e728 = paths[0u];
                    let _e730 = paths[1u];
                    let _e732 = paths[2u];
                    let _e737 = width;
                    exitT = ((_e726 + max(0f, min(_e728, min(_e730, _e732)))) + (_e737 * 0.00025f));
                    let _e740 = begin;
                    j_1 = _e740;
                    loop {
                        let _e741 = j_1;
                        let _e742 = end;
                        if (_e741 < _e742) {
                            let _e745 = h[2u];
                            let _e746 = j_1;
                            let _e749 = j_1;
                            let _e754 = unnamed_1.scene[(_e745 + (_e746 / 4u))][(_e749 % 4u)];
                            id = bitcast<u32>(_e754);
                            let _e756 = id;
                            let _e758 = dims[3u];
                            let _e759 = (_e756 >= _e758);
                            phi_1460_ = _e759;
                            if !(_e759) {
                                let _e761 = id;
                                let _e762 = size;
                                let _e764 = h[3u];
                                phi_1460_ = (_e761 >= ((_e762 - _e764) / 3u));
                            }
                            let _e769 = phi_1460_;
                            if _e769 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e771 = h[3u];
                            let _e772 = id;
                            a_1 = (_e771 + (3u * _e772));
                            let _e775 = a_1;
                            let _e776 = a_1;
                            let _e778 = a_1;
                            let _e780 = p_1;
                            param_13 = _e780;
                            let _e781 = turn_2;
                            param_14 = _e781;
                            let _e782 = shear;
                            param_15 = _e782;
                            let _e784 = aligned[2u];
                            param_16 = _e784;
                            let _e787 = unnamed_1.scene[_e775];
                            param_17 = _e787.xyz;
                            let _e791 = unnamed_1.scene[(_e776 + 1u)];
                            param_18 = _e791.xyz;
                            let _e795 = unnamed_1.scene[(_e778 + 2u)];
                            param_19 = _e795.xyz;
                            let _e797 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e797;
                            let _e798 = distance_;
                            let _e799 = (*epsilon);
                            let _e800 = (_e798 >= _e799);
                            phi_1507_ = _e800;
                            if _e800 {
                                let _e801 = distance_;
                                let _e802 = (*best_1);
                                phi_1507_ = (_e801 < _e802);
                            }
                            let _e805 = phi_1507_;
                            if _e805 {
                                let _e806 = (*anyHit);
                                if _e806 {
                                    let _e807 = j_1;
                                    end = _e807;
                                    let _e808 = t;
                                    stop = _e808;
                                    let _e810 = footer[0u];
                                    instance = _e810;
                                }
                                let _e811 = distance_;
                                (*best_1) = _e811;
                                let _e813 = h[1u];
                                let _e814 = id;
                                found = bitcast<i32>((_e813 + _e814));
                                let _e817 = axes;
                                sdfNormal = _e817;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e818 = j_1;
                            j_1 = (_e818 + bitcast<u32>(1i));
                        }
                    }
                    let _e821 = stop;
                    let _e822 = (*best_1);
                    stop = min(_e821, _e822);
                    let _e824 = exitT;
                    let _e825 = t;
                    let _e826 = safe;
                    t = max(_e824, (_e825 + _e826));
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
            let _e829 = instance;
            instance = (_e829 + bitcast<u32>(1i));
        }
    }
    let _e832 = found;
    return _e832;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_4: vec3<f32>;
    var normal: vec3<f32>;
    var denom: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_1615_: bool;

    let _e115 = (*light).u;
    u_1 = _e115.xyz;
    let _e118 = (*light).v;
    v_4 = _e118.xyz;
    let _e120 = u_1;
    let _e121 = v_4;
    normal = cross(_e120, _e121);
    let _e123 = normal;
    let _e124 = (*d_1);
    denom = dot(_e123, _e124);
    let _e126 = denom;
    if (_e126 == 0f) {
        let _e128 = (*limit_1);
        return _e128;
    }
    let _e129 = normal;
    let _e131 = (*light).center;
    let _e133 = (*p_2);
    let _e136 = denom;
    t_1 = (dot(_e129, (_e131.xyz - _e133)) / _e136);
    let _e138 = t_1;
    let _e141 = unnamed.originBias[3u];
    let _e144 = t_1;
    let _e145 = (*limit_1);
    if !(((_e138 > (_e141 * 0.004f)) && (_e144 < _e145))) {
        let _e149 = (*limit_1);
        return _e149;
    }
    let _e150 = (*p_2);
    let _e152 = (*light).center;
    let _e155 = t_1;
    let _e156 = (*d_1);
    q_1 = ((_e150 - _e152.xyz) + (_e156 * _e155));
    let _e159 = q_1;
    let _e160 = u_1;
    let _e163 = u_1;
    let _e164 = u_1;
    let _e166 = (abs(dot(_e159, _e160)) <= dot(_e163, _e164));
    phi_1615_ = _e166;
    if _e166 {
        let _e167 = q_1;
        let _e168 = v_4;
        let _e171 = v_4;
        let _e172 = v_4;
        phi_1615_ = (abs(dot(_e167, _e168)) <= dot(_e171, _e172));
    }
    let _e176 = phi_1615_;
    let _e177 = t_1;
    let _e178 = (*limit_1);
    return select(_e178, _e177, _e176);
}

fn panelCount_u0028_() -> u32 {
    let _e106 = unnamed.counts[3u];
    return min(_e106, 8u);
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e105 = (*x);
    return ((bitcast<u32>(_e105) & 2147483647u) == 2139095040u);
}

fn finite3_u0028_vf3_u003b(v_5: ptr<function, vec3<f32>>) -> bool {
    var param_20: vec3<f32>;
    var param_21: vec3<f32>;
    var phi_1633_: bool;

    let _e107 = (*v_5);
    param_20 = _e107;
    let _e108 = nanBits_u0028_vf3_u003b((&param_20));
    let _e110 = !(any(_e108));
    phi_1633_ = _e110;
    if _e110 {
        let _e111 = (*v_5);
        param_21 = _e111;
        let _e112 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_1633_ = !(any(_e112));
    }
    let _e116 = phi_1633_;
    return _e116;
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
    var phi_1647_: bool;
    var phi_1657_: bool;
    var phi_1664_: bool;
    var phi_1738_: bool;

    (*back) = false;
    let _e124 = (*p_3);
    param_22 = _e124;
    let _e125 = finite3_u0028_vf3_u003b((&param_22));
    let _e126 = !(_e125);
    phi_1647_ = _e126;
    if !(_e126) {
        let _e128 = (*d_2);
        param_23 = _e128;
        let _e129 = finite3_u0028_vf3_u003b((&param_23));
        phi_1647_ = !(_e129);
    }
    let _e132 = phi_1647_;
    phi_1657_ = _e132;
    if !(_e132) {
        let _e134 = (*limit_2);
        let _e135 = eps;
        phi_1657_ = !((_e134 > _e135));
    }
    let _e139 = phi_1657_;
    phi_1664_ = _e139;
    if !(_e139) {
        let _e141 = (*limit_2);
        param_24 = _e141;
        let _e142 = infiniteBits_u0028_f1_u003b((&param_24));
        phi_1664_ = _e142;
    }
    let _e144 = phi_1664_;
    if _e144 {
        let _e145 = (*limit_2);
        return _e145;
    }
    i_1 = 0u;
    loop {
        let _e146 = i_1;
        let _e147 = panelCount_u0028_();
        if (_e146 < _e147) {
            let _e149 = i_1;
            let _e152 = unnamed.panels[_e149];
            param_25.center = _e152.center;
            param_25.u = _e152.u;
            param_25.v = _e152.v;
            param_25.radiance = _e152.radiance;
            let _e161 = (*p_3);
            param_26 = _e161;
            let _e162 = (*d_2);
            param_27 = _e162;
            let _e163 = (*limit_2);
            param_28 = _e163;
            let _e164 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_25), (&param_26), (&param_27), (&param_28));
            (*limit_2) = _e164;
            continue;
        } else {
            break;
        }
        continuing {
            let _e165 = i_1;
            i_1 = (_e165 + bitcast<u32>(1i));
        }
    }
    let _e168 = (*limit_2);
    let _e169 = eps;
    if !((_e168 > _e169)) {
        let _e172 = (*limit_2);
        return _e172;
    }
    let _e173 = (*p_3);
    param_29 = _e173;
    let _e174 = (*d_2);
    param_30 = _e174;
    let _e175 = (*limit_2);
    param_31 = _e175;
    let _e176 = eps;
    param_32 = _e176;
    param_33 = false;
    let _e177 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_29), (&param_30), (&param_31), (&param_32), (&param_33), (&param_34));
    let _e178 = param_34;
    t_2 = _e178;
    id_1 = _e177;
    let _e179 = id_1;
    let _e180 = (_e179 >= 0i);
    phi_1738_ = _e180;
    if _e180 {
        let _e181 = sdfNormal;
        let _e182 = id_1;
        let _e187 = unnamed_1.scene[(2u * bitcast<u32>(_e182))];
        let _e190 = (*d_2);
        phi_1738_ = (dot((_e181 * _e187.xyz), _e190) > 0f);
    }
    let _e194 = phi_1738_;
    (*back) = _e194;
    let _e195 = t_2;
    return _e195;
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
    var phi_1770_: bool;

    let _e115 = (*offsetPos);
    let _e116 = (*point);
    delta = (_e115 - _e116);
    let _e118 = delta;
    let _e119 = (*normal_1);
    let _e121 = eps;
    if !((dot(_e118, _e119) > _e121)) {
        return false;
    }
    let _e124 = delta;
    distance_1 = length(_e124);
    let _e126 = distance_1;
    let _e127 = eps;
    let _e130 = !((_e126 > (2f * _e127)));
    phi_1770_ = _e130;
    if !(_e130) {
        let _e132 = distance_1;
        param_35 = _e132;
        let _e133 = infiniteBits_u0028_f1_u003b((&param_35));
        phi_1770_ = _e133;
    }
    let _e135 = phi_1770_;
    if _e135 {
        return false;
    }
    let _e136 = delta;
    let _e137 = distance_1;
    let _e140 = distance_1;
    let _e141 = eps;
    let _e143 = (*point);
    param_36 = _e143;
    param_37 = (_e136 / vec3(_e137));
    param_38 = (_e140 - _e141);
    let _e144 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_36), (&param_37), (&param_38), (&param_39));
    let _e145 = param_39;
    back_1 = _e145;
    let _e146 = distance_1;
    let _e147 = eps;
    return (_e144 >= (_e146 - _e147));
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
    var phi_2691_: bool;

    let _e113 = (*index_2);
    let _e115 = surface[_e113];
    w_1 = _e115;
    let _e116 = w_1;
    if (_e116 == 0u) {
        return;
    }
    let _e118 = w_1;
    let _e121 = unnamed_2.rows[_e118];
    pt = bitcast<vec3<f32>>(_e121.xyz);
    let _e124 = w_1;
    let _e128 = unnamed_2.rows[(_e124 + 1u)];
    normal_2 = bitcast<vec3<f32>>(_e128.xyz);
    let _e131 = (*index_2);
    let _e133 = seen[_e131];
    mask = _e133;
    k_1 = 1u;
    loop {
        let _e134 = k_1;
        if (_e134 < 5u) {
            let _e136 = k_1;
            let _e138 = quality[_e136];
            let _e140 = ((_e138 & 1u) != 0u);
            phi_2691_ = _e140;
            if _e140 {
                let _e141 = anchor;
                let _e142 = k_1;
                let _e144 = offsets[_e142];
                param_40 = (_e141 + _e144);
                let _e146 = pt;
                param_41 = _e146;
                let _e147 = normal_2;
                param_42 = _e147;
                let _e148 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_40), (&param_41), (&param_42));
                phi_2691_ = _e148;
            }
            let _e150 = phi_2691_;
            if _e150 {
                let _e151 = k_1;
                let _e154 = mask;
                mask = (_e154 | (1u << bitcast<u32>(_e151)));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e156 = k_1;
            k_1 = (_e156 + bitcast<u32>(1i));
        }
    }
    let _e159 = (*index_2);
    let _e160 = mask;
    seen[_e159] = _e160;
    return;
}

fn duplicate_u0028_u1_u003b(k_2: ptr<function, u32>) -> bool {
    var j_2: u32;

    j_2 = 0u;
    loop {
        let _e106 = j_2;
        let _e107 = (*k_2);
        if (_e106 < _e107) {
            let _e109 = (*k_2);
            let _e111 = offsets[_e109];
            let _e112 = j_2;
            let _e114 = offsets[_e112];
            if all((_e111 == _e114)) {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e117 = j_2;
            j_2 = (_e117 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn boundOffset_u0028_vf3_u003b(v_6: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e105 = (*v_6);
    let _e106 = (*v_6);
    let _e107 = spacing;
    return (_e105 * min(1f, (0.44999f / max(length((_e106 / _e107)), 0.000000000001f))));
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e106 = gl_LocalInvocationIndex_1;
    if (_e106 == 0u) {
        let _e108 = (*value);
        ddgiDecision = _e108;
    }
    let _e109 = workgroupUniformLoad(&ddgiDecision); result = _e109;
    let _e110 = result;
    return _e110;
}

fn findTargets_u0028_() {
    var best_2: f32;
    var second: f32;
    var c_2: u32;
    var i_2: u32;
    var index_3: u32;
    var w_2: u32;
    var area: f32;
    var phi_2605_: bool;

    let _e112 = quality[0i];
    choose = select(0u, 1u, (_e112 != 3u));
    target_[1i] = 0u;
    target_[0i] = 0u;
    best_2 = 0f;
    second = 0f;
    c_2 = 0u;
    loop {
        let _e117 = c_2;
        if (_e117 < 8u) {
            i_2 = 0u;
            loop {
                let _e119 = i_2;
                let _e120 = c_2;
                let _e123 = ranges[_e120][1u];
                if (_e119 < _e123) {
                    let _e125 = c_2;
                    let _e127 = i_2;
                    index_3 = ((48u * _e125) + _e127);
                    let _e129 = index_3;
                    let _e131 = surface[_e129];
                    w_2 = _e131;
                    let _e132 = w_2;
                    let _e133 = (_e132 == 0u);
                    phi_2605_ = _e133;
                    if !(_e133) {
                        let _e135 = index_3;
                        let _e137 = seen[_e135];
                        phi_2605_ = (_e137 != 0u);
                    }
                    let _e140 = phi_2605_;
                    if _e140 {
                        continue;
                    }
                    choose = 1u;
                    let _e141 = w_2;
                    let _e145 = unnamed_2.rows[_e141][3u];
                    area = bitcast<f32>(_e145);
                    let _e147 = area;
                    let _e148 = best_2;
                    if (_e147 > _e148) {
                        let _e151 = target_[0i];
                        target_[1i] = _e151;
                        let _e153 = best_2;
                        second = _e153;
                        let _e154 = w_2;
                        target_[0i] = _e154;
                        let _e156 = area;
                        best_2 = _e156;
                    } else {
                        let _e157 = area;
                        let _e158 = second;
                        if (_e157 > _e158) {
                            let _e160 = w_2;
                            target_[1i] = _e160;
                            let _e162 = area;
                            second = _e162;
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e163 = i_2;
                    i_2 = (_e163 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e166 = c_2;
            c_2 = (_e166 + bitcast<u32>(1i));
        }
    }
    return;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e105 = unnamed.counts;
    return clamp(_e105.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_5: vec4<u32>;

    let _e106 = (*level);
    if (_e106 == 0u) {
        let _e109 = unnamed.nearRing;
        local_5 = _e109;
    } else {
        let _e111 = unnamed.farRing;
        local_5 = _e111;
    }
    let _e112 = local_5;
    let _e114 = gridSize_u0028_();
    return (_e112.xyz % _e114);
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_6: vec4<f32>;

    let _e106 = (*level_1);
    if (_e106 == 0u) {
        let _e109 = unnamed.stepLimit;
        local_6 = _e109;
    } else {
        let _e111 = unnamed.farStepLimit;
        local_6 = _e111;
    }
    let _e112 = local_6;
    return _e112;
}

fn levelOrigin_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_7: vec4<f32>;

    let _e106 = (*level_2);
    if (_e106 == 0u) {
        let _e109 = unnamed.originBias;
        local_7 = _e109;
    } else {
        let _e111 = unnamed.farOriginBias;
        local_7 = _e111;
    }
    let _e112 = local_7;
    return _e112;
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e105 = gridSize_u0028_();
    s_1 = _e105;
    let _e107 = s_1[0u];
    let _e109 = s_1[1u];
    let _e112 = s_1[2u];
    return ((_e107 * _e109) * _e112);
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_3: u32;
    var s_2: vec3<u32>;
    var p_4: vec3<u32>;
    var param_43: u32;
    var param_44: u32;
    var param_45: u32;

    let _e111 = (*slot_1);
    let _e112 = levelSize_u0028_();
    level_3 = (_e111 / _e112);
    let _e114 = gridSize_u0028_();
    s_2 = _e114;
    let _e115 = (*slot_1);
    let _e117 = s_2[0u];
    let _e119 = (*slot_1);
    let _e121 = s_2[0u];
    let _e124 = s_2[1u];
    let _e126 = (*slot_1);
    let _e128 = s_2[0u];
    let _e130 = s_2[1u];
    let _e134 = s_2[2u];
    p_4 = vec3<u32>((_e115 % _e117), ((_e119 / _e121) % _e124), ((_e126 / (_e128 * _e130)) % _e134));
    let _e137 = level_3;
    param_43 = _e137;
    let _e138 = levelOrigin_u0028_u1_u003b((&param_43));
    let _e140 = level_3;
    param_44 = _e140;
    let _e141 = levelStep_u0028_u1_u003b((&param_44));
    let _e143 = p_4;
    let _e144 = s_2;
    let _e146 = level_3;
    param_45 = _e146;
    let _e147 = ring_u0028_u1_u003b((&param_45));
    let _e149 = s_2;
    return (_e138.xyz + (_e141.xyz * vec3<f32>((((_e143 + _e144) - _e147) % _e149))));
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_3: vec3<u32>;
    var p_5: vec3<u32>;
    var param_46: u32;

    let _e109 = gridSize_u0028_();
    s_3 = _e109;
    let _e112 = unnamed.frame[3u];
    if (_e112 == 0u) {
        let _e115 = (*logical)[0u];
        let _e117 = s_3[0u];
        let _e119 = (*logical)[1u];
        let _e121 = s_3[1u];
        let _e123 = (*logical)[2u];
        return (_e115 + (_e117 * (_e119 + (_e121 * _e123))));
    }
    let _e128 = (*logical);
    let _e129 = (*level_4);
    param_46 = _e129;
    let _e130 = ring_u0028_u1_u003b((&param_46));
    let _e132 = s_3;
    p_5 = ((_e128 + _e130) % _e132);
    let _e134 = (*level_4);
    let _e135 = levelSize_u0028_();
    let _e138 = p_5[0u];
    let _e141 = s_3[0u];
    let _e143 = p_5[1u];
    let _e145 = s_3[1u];
    let _e147 = p_5[2u];
    return (((_e134 * _e135) + _e138) + (_e141 * (_e143 + (_e145 * _e147))));
}

fn corner_u0028_u1_u003b(i_3: ptr<function, u32>) -> vec3<i32> {
    let _e105 = (*i_3);
    let _e108 = (*i_3);
    let _e113 = (*i_3);
    return vec3<i32>(bitcast<i32>((_e105 & 1u)), bitcast<i32>(((_e108 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e113 >> bitcast<u32>(2u))));
}

fn findRequired_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b(index_4: ptr<function, u32>, level_5: ptr<function, u32>, logical_1: ptr<function, vec3<i32>>, slots: ptr<function, u32>) {
    var c_3: u32;
    var i_4: u32;
    var w_3: u32;
    var pt_1: vec3<f32>;
    var normal_3: vec3<f32>;
    var base: vec3<i32>;
    var param_47: u32;
    var j_3: u32;
    var other: u32;
    var param_48: u32;
    var param_49: vec3<u32>;
    var param_50: u32;
    var meta_: vec4<f32>;
    var param_51: u32;
    var param_52: vec3<f32>;
    var param_53: vec3<f32>;
    var param_54: vec3<f32>;
    var param_55: vec3<f32>;
    var param_56: vec3<f32>;
    var param_57: vec3<f32>;
    var phi_2526_: bool;
    var phi_2551_: bool;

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
    let _e162 = (*logical_1);
    let _e163 = c_3;
    param_47 = _e163;
    let _e164 = corner_u0028_u1_u003b((&param_47));
    base = (_e162 - _e164);
    let _e168 = unnamed.frame[0u];
    if (_e168 != 0u) {
        j_3 = 0u;
        loop {
            let _e170 = j_3;
            if (_e170 < 8u) {
                let _e172 = j_3;
                let _e173 = c_3;
                if (_e172 == _e173) {
                    continue;
                }
                let _e175 = base;
                let _e176 = j_3;
                param_48 = _e176;
                let _e177 = corner_u0028_u1_u003b((&param_48));
                param_49 = bitcast<vec3<u32>>((_e175 + _e177));
                let _e180 = (*level_5);
                param_50 = _e180;
                let _e181 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_49), (&param_50));
                other = _e181;
                let _e182 = other;
                let _e183 = (*slots);
                if (_e182 >= _e183) {
                    continue;
                }
                let _e185 = other;
                let _e190 = unnamed_3.atlas[((_e185 * 321u) + 320u)];
                meta_ = _e190;
                let _e192 = meta_[3u];
                let _e193 = (_e192 > 0f);
                phi_2526_ = _e193;
                if _e193 {
                    let _e194 = other;
                    param_51 = _e194;
                    let _e195 = gridPosition_u0028_u1_u003b((&param_51));
                    let _e196 = meta_;
                    param_52 = (_e195 + _e196.xyz);
                    let _e199 = pt_1;
                    param_53 = _e199;
                    let _e200 = normal_3;
                    param_54 = _e200;
                    let _e201 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_52), (&param_53), (&param_54));
                    phi_2526_ = _e201;
                }
                let _e203 = phi_2526_;
                if _e203 {
                    return;
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e204 = j_3;
                j_3 = (_e204 + bitcast<u32>(1i));
            }
        }
    }
    let _e207 = (*index_4);
    let _e208 = w_3;
    surface[_e207] = _e208;
    let _e211 = quality[0i];
    let _e213 = ((_e211 & 1u) != 0u);
    phi_2551_ = _e213;
    if _e213 {
        let _e214 = anchor;
        let _e216 = offsets[0i];
        param_55 = (_e214 + _e216);
        let _e218 = pt_1;
        param_56 = _e218;
        let _e219 = normal_3;
        param_57 = _e219;
        let _e220 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_55), (&param_56), (&param_57));
        phi_2551_ = _e220;
    }
    let _e222 = phi_2551_;
    if _e222 {
        let _e223 = (*index_4);
        seen[_e223] = 1u;
    }
    return;
}

fn inspect_u0028_vf3_u003b_f1_u003b_u1_u003b(p_6: ptr<function, vec3<f32>>, inset: ptr<function, f32>, start_1: ptr<function, u32>) -> Clearance {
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
    var param_58: vec3<f32>;
    var param_59: vec3<f32>;
    var param_60: f32;
    var param_61: bool;
    var inside_1: bool;
    var escape: vec3<f32>;
    var local_8: vec3<f32>;
    var phi_1901_: bool;
    var phi_1902_: bool;
    var phi_1972_: bool;

    backs = 0u;
    nearBack = 1000000000000000000000000000000f;
    nearFront = 1000000000000000000000000000000f;
    farFront = 0f;
    backDir = vec3<f32>(0f, 0f, 0f);
    frontDir = vec3<f32>(0f, 0f, 0f);
    farDir = vec3<f32>(0f, 0f, 0f);
    let _e130 = traceLimit;
    limit_3 = _e130;
    nearby = false;
    i_5 = 0u;
    loop {
        let _e131 = i_5;
        if (_e131 < 32u) {
            let _e133 = (*start_1);
            let _e134 = i_5;
            let _e137 = observations[(_e133 + _e134)];
            hit = _e137;
            let _e138 = hit;
            d_3 = _e138.xyz;
            let _e141 = hit[3u];
            t_3 = abs(_e141);
            let _e144 = hit[3u];
            back_2 = (_e144 < 0f);
            let _e146 = back_2;
            if _e146 {
                let _e147 = backs;
                backs = (_e147 + bitcast<u32>(1i));
                let _e150 = t_3;
                let _e151 = nearBack;
                if (_e150 < _e151) {
                    let _e153 = t_3;
                    nearBack = _e153;
                    let _e154 = d_3;
                    backDir = _e154;
                }
            } else {
                let _e155 = nearby;
                phi_1902_ = _e155;
                if !(_e155) {
                    let _e157 = t_3;
                    let _e158 = limit_3;
                    let _e159 = (_e157 < _e158);
                    phi_1901_ = _e159;
                    if _e159 {
                        let _e160 = d_3;
                        let _e162 = t_3;
                        let _e164 = spacing;
                        phi_1901_ = all(((abs(_e160) * _e162) <= _e164));
                    }
                    let _e168 = phi_1901_;
                    phi_1902_ = _e168;
                }
                let _e170 = phi_1902_;
                nearby = _e170;
                let _e171 = t_3;
                let _e172 = nearFront;
                if (_e171 < _e172) {
                    let _e174 = t_3;
                    nearFront = _e174;
                    let _e175 = d_3;
                    frontDir = _e175;
                } else {
                    let _e176 = t_3;
                    let _e177 = farFront;
                    if (_e176 > _e177) {
                        let _e179 = t_3;
                        farFront = _e179;
                        let _e180 = d_3;
                        farDir = _e180;
                    }
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e181 = i_5;
            i_5 = (_e181 + bitcast<u32>(1i));
        }
    }
    let _e184 = nearFront;
    let _e185 = (*inset);
    if (_e184 < _e185) {
        let _e187 = frontDir;
        let _e189 = (*inset);
        let _e191 = (*p_6);
        param_58 = _e191;
        param_59 = -(_e187);
        param_60 = (2f * _e189);
        let _e192 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_58), (&param_59), (&param_60), (&param_61));
        let _e193 = param_61;
        unused = _e193;
        opposite = _e192;
        let _e194 = (*inset);
        let _e195 = nearFront;
        let _e196 = opposite;
        (*inset) = min(_e194, (0.5f * (_e195 + _e196)));
    }
    let _e200 = backs;
    inside_1 = (_e200 >= 8u);
    let _e202 = inside_1;
    if _e202 {
        let _e203 = backDir;
        let _e204 = nearBack;
        let _e205 = (*inset);
        local_8 = (_e203 * (_e204 + (0.5f * _e205)));
    } else {
        local_8 = vec3<f32>(0f, 0f, 0f);
    }
    let _e209 = local_8;
    escape = _e209;
    let _e210 = inside_1;
    let _e212 = nearFront;
    let _e213 = (*inset);
    let _e215 = (!(_e210) && (_e212 < _e213));
    phi_1972_ = _e215;
    if _e215 {
        let _e216 = frontDir;
        let _e217 = farDir;
        phi_1972_ = (dot(_e216, _e217) <= 0f);
    }
    let _e221 = phi_1972_;
    if _e221 {
        let _e222 = farDir;
        escape = _e222;
    }
    let _e223 = inside_1;
    let _e225 = nearby;
    let _e227 = nearFront;
    let _e228 = (*inset);
    let _e230 = escape;
    return Clearance((!(_e223) && _e225), (_e227 >= _e228), _e230);
}

fn assess_u0028_u1_u003b_u1_u003b_f1_u003b(k_3: ptr<function, u32>, start_2: ptr<function, u32>, inset_1: ptr<function, f32>) -> vec3<f32> {
    var test: Clearance;
    var param_62: vec3<f32>;
    var param_63: f32;
    var param_64: u32;

    let _e111 = anchor;
    let _e112 = (*k_3);
    let _e114 = offsets[_e112];
    param_62 = (_e111 + _e114);
    let _e116 = (*inset_1);
    param_63 = _e116;
    let _e117 = (*start_2);
    param_64 = _e117;
    let _e118 = inspect_u0028_vf3_u003b_f1_u003b_u1_u003b((&param_62), (&param_63), (&param_64));
    test = _e118;
    let _e119 = (*k_3);
    let _e121 = test.valid;
    let _e124 = test.clear;
    quality[_e119] = (select(0u, 1u, _e121) | (select(0u, 1u, _e124) << bitcast<u32>(1u)));
    let _e131 = test.escape;
    return _e131;
}

fn placementDirection_u0028_u1_u003b(i_6: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var a_2: f32;

    let _e107 = (*i_6);
    z = (1f - (((2f * f32(_e107)) + 1f) / 32f));
    let _e113 = (*i_6);
    a_2 = (6.2831855f * fract((f32(_e113) * 0.618034f)));
    let _e118 = z;
    let _e119 = z;
    let _e123 = a_2;
    let _e125 = a_2;
    let _e128 = (vec2<f32>(cos(_e123), sin(_e125)) * sqrt((1f - (_e118 * _e119))));
    let _e129 = z;
    return vec3<f32>(_e128.x, _e128.y, _e129);
}

fn observe_u0028_vf3_u003b_u1_u003b(offset: ptr<function, vec3<f32>>, i_7: ptr<function, u32>) -> vec4<f32> {
    var d_4: vec3<f32>;
    var param_65: u32;
    var t_4: f32;
    var back_3: bool;
    var param_66: vec3<f32>;
    var param_67: vec3<f32>;
    var param_68: f32;
    var param_69: bool;
    var local_9: f32;

    let _e115 = (*i_7);
    param_65 = _e115;
    let _e116 = placementDirection_u0028_u1_u003b((&param_65));
    d_4 = _e116;
    let _e117 = anchor;
    let _e118 = (*offset);
    param_66 = (_e117 + _e118);
    let _e120 = d_4;
    param_67 = _e120;
    let _e121 = traceLimit;
    param_68 = _e121;
    let _e122 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_66), (&param_67), (&param_68), (&param_69));
    let _e123 = param_69;
    back_3 = _e123;
    t_4 = _e122;
    let _e124 = d_4;
    let _e125 = back_3;
    if _e125 {
        let _e126 = t_4;
        local_9 = -(_e126);
    } else {
        let _e128 = t_4;
        local_9 = _e128;
    }
    let _e129 = local_9;
    return vec4<f32>(_e124.x, _e124.y, _e124.z, _e129);
}

fn before_u0028_vi3_u003b_vi3_u003b(a_3: ptr<function, vec3<i32>>, b_1: ptr<function, vec3<i32>>) -> bool {
    var local_10: bool;
    var local_11: bool;

    let _e109 = (*a_3)[0u];
    let _e111 = (*b_1)[0u];
    if (_e109 != _e111) {
        let _e114 = (*a_3)[0u];
        let _e116 = (*b_1)[0u];
        local_10 = (_e114 < _e116);
    } else {
        let _e119 = (*a_3)[1u];
        let _e121 = (*b_1)[1u];
        if (_e119 != _e121) {
            let _e124 = (*a_3)[1u];
            let _e126 = (*b_1)[1u];
            local_11 = (_e124 < _e126);
        } else {
            let _e129 = (*a_3)[2u];
            let _e131 = (*b_1)[2u];
            local_11 = (_e129 < _e131);
        }
        let _e133 = local_11;
        local_10 = _e133;
    }
    let _e134 = local_10;
    return _e134;
}

fn proposal_u0028_u1_u003b(slot_2: ptr<function, u32>) -> u32 {
    let _e105 = (*slot_2);
    return (28u + (2u * _e105));
}

fn witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b(level_6: ptr<function, u32>, cell_1: ptr<function, vec3<i32>>, slots_1: ptr<function, u32>) -> vec2<u32> {
    var first_1: u32;
    var count: u32;
    var cap: u32;
    var param_70: u32;
    var lo_1: u32;
    var hi_1: u32;
    var mid: u32;
    var param_71: vec3<i32>;
    var param_72: vec3<i32>;
    var start_3: u32;
    var end_1: u32;
    var phi_2057_: bool;
    var phi_2113_: bool;

    let _e118 = (*level_6);
    let _e122 = unnamed_2.rows[_e118][3u];
    first_1 = _e122;
    let _e123 = (*level_6);
    let _e127 = unnamed_2.rows[2i][_e123];
    count = _e127;
    cap = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows))));
    let _e132 = first_1;
    let _e133 = (*slots_1);
    param_70 = _e133;
    let _e134 = proposal_u0028_u1_u003b((&param_70));
    let _e136 = first_1;
    let _e137 = cap;
    let _e139 = ((_e132 < _e134) || (_e136 >= _e137));
    phi_2057_ = _e139;
    if !(_e139) {
        let _e141 = count;
        let _e142 = cap;
        let _e143 = first_1;
        phi_2057_ = (_e141 >= (_e142 - _e143));
    }
    let _e147 = phi_2057_;
    if _e147 {
        return vec2<u32>(0u, 0u);
    }
    lo_1 = 0u;
    let _e148 = count;
    hi_1 = _e148;
    loop {
        let _e149 = lo_1;
        let _e150 = hi_1;
        if (_e149 < _e150) {
            let _e152 = lo_1;
            let _e153 = hi_1;
            let _e154 = lo_1;
            mid = (_e152 + ((_e153 - _e154) / 2u));
            let _e158 = first_1;
            let _e159 = mid;
            let _e163 = unnamed_2.rows[(_e158 + _e159)];
            param_71 = bitcast<vec3<i32>>(_e163.xyz);
            let _e166 = (*cell_1);
            param_72 = _e166;
            let _e167 = before_u0028_vi3_u003b_vi3_u003b((&param_71), (&param_72));
            if _e167 {
                let _e168 = mid;
                lo_1 = (_e168 + 1u);
            } else {
                let _e170 = mid;
                hi_1 = _e170;
            }
            continue;
        } else {
            break;
        }
    }
    let _e171 = lo_1;
    let _e172 = count;
    let _e173 = (_e171 == _e172);
    phi_2113_ = _e173;
    if !(_e173) {
        let _e175 = first_1;
        let _e176 = lo_1;
        let _e180 = unnamed_2.rows[(_e175 + _e176)];
        let _e183 = (*cell_1);
        phi_2113_ = any((bitcast<vec3<i32>>(_e180.xyz) != _e183));
    }
    let _e187 = phi_2113_;
    if _e187 {
        return vec2<u32>(0u, 0u);
    }
    let _e188 = first_1;
    let _e189 = lo_1;
    let _e194 = unnamed_2.rows[(_e188 + _e189)][3u];
    start_3 = _e194;
    let _e195 = first_1;
    let _e196 = lo_1;
    let _e202 = unnamed_2.rows[((_e195 + _e196) + 1u)][3u];
    end_1 = _e202;
    let _e203 = start_3;
    let _e204 = first_1;
    let _e205 = count;
    let _e208 = end_1;
    let _e209 = cap;
    let _e212 = end_1;
    let _e213 = start_3;
    if (((_e203 <= (_e204 + _e205)) || (_e208 > _e209)) || (_e212 < _e213)) {
        return vec2<u32>(0u, 0u);
    }
    let _e216 = start_3;
    let _e217 = end_1;
    let _e218 = start_3;
    return vec2<u32>(_e216, min(((_e217 - _e218) / 2u), 48u));
}

fn inGrid_u0028_vi3_u003b(p_7: ptr<function, vec3<i32>>) -> bool {
    var phi_554_: bool;

    let _e105 = (*p_7);
    let _e107 = all((_e105 >= vec3<i32>(0i, 0i, 0i)));
    phi_554_ = _e107;
    if _e107 {
        let _e108 = (*p_7);
        let _e109 = gridSize_u0028_();
        phi_554_ = all((_e108 < bitcast<vec3<i32>>(_e109)));
    }
    let _e114 = phi_554_;
    return _e114;
}

fn place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b(probe: ptr<function, u32>, level_7: ptr<function, u32>, slots_2: ptr<function, u32>, logical_2: ptr<function, vec3<i32>>, absolute: ptr<function, vec3<i32>>, old: ptr<function, vec3<f32>>, inset_2: ptr<function, f32>) {
    var at_1: u32;
    var param_73: u32;
    var lane: u32;
    var base_1: vec3<i32>;
    var param_74: u32;
    var param_75: vec3<i32>;
    var param_76: vec3<i32>;
    var local_12: vec2<u32>;
    var param_77: u32;
    var param_78: u32;
    var param_79: vec3<i32>;
    var param_80: u32;
    var param_81: vec3<f32>;
    var param_82: u32;
    var escape_1: vec3<f32>;
    var param_83: u32;
    var param_84: u32;
    var param_85: f32;
    var i_8: u32;
    var param_86: u32;
    var param_87: u32;
    var param_88: vec3<i32>;
    var param_89: u32;
    var param_90: u32;
    var w_4: u32;
    var offset_1: vec3<f32>;
    var pt_2: vec3<f32>;
    var n: vec3<f32>;
    var gap: f32;
    var back_4: bool;
    var param_91: vec3<f32>;
    var param_92: vec3<f32>;
    var param_93: f32;
    var param_94: bool;
    var param_95: vec3<f32>;
    var k_4: u32;
    var test_1: bool;
    var param_96: u32;
    var param_97: vec3<f32>;
    var param_98: u32;
    var param_99: u32;
    var param_100: u32;
    var param_101: f32;
    var i_9: u32;
    var param_102: u32;
    var param_103: u32;
    var phi_2884_: bool;

    let _e157 = (*probe);
    param_73 = _e157;
    let _e158 = proposal_u0028_u1_u003b((&param_73));
    at_1 = _e158;
    let _e159 = gl_LocalInvocationIndex_1;
    lane = _e159;
    let _e160 = lane;
    if (_e160 == 0u) {
        atomicStore((&incomplete), 0u);
        let _e162 = (*old);
        offsets[0i] = _e162;
        offsets[1i] = vec3<f32>(0f, 0f, 0f);
    }
    let _e165 = lane;
    if (_e165 < 8u) {
        let _e167 = (*logical_2);
        let _e168 = lane;
        param_74 = _e168;
        let _e169 = corner_u0028_u1_u003b((&param_74));
        base_1 = (_e167 - _e169);
        let _e171 = lane;
        let _e172 = base_1;
        param_75 = _e172;
        let _e173 = inGrid_u0028_vi3_u003b((&param_75));
        phi_2884_ = _e173;
        if _e173 {
            let _e174 = base_1;
            param_76 = (_e174 + vec3<i32>(1i, 1i, 1i));
            let _e176 = inGrid_u0028_vi3_u003b((&param_76));
            phi_2884_ = _e176;
        }
        let _e178 = phi_2884_;
        if _e178 {
            let _e179 = (*absolute);
            let _e180 = lane;
            param_77 = _e180;
            let _e181 = corner_u0028_u1_u003b((&param_77));
            let _e183 = (*level_7);
            param_78 = _e183;
            param_79 = (_e179 - _e181);
            let _e184 = (*slots_2);
            param_80 = _e184;
            let _e185 = witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b((&param_78), (&param_79), (&param_80));
            local_12 = _e185;
        } else {
            local_12 = vec2<u32>(0u, 0u);
        }
        let _e186 = local_12;
        ranges[_e171] = _e186;
    }
    let _e188 = lane;
    if (_e188 < 32u) {
        let _e190 = lane;
        let _e191 = (*old);
        param_81 = _e191;
        let _e192 = lane;
        param_82 = _e192;
        let _e193 = observe_u0028_vf3_u003b_u1_u003b((&param_81), (&param_82));
        observations[_e190] = _e193;
    }
    workgroupBarrier();
    let _e195 = lane;
    if (_e195 == 0u) {
        let _e197 = (*old);
        param_83 = 0u;
        param_84 = 0u;
        let _e198 = (*inset_2);
        param_85 = _e198;
        let _e199 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_83), (&param_84), (&param_85));
        escape_1 = (_e197 + _e199);
        let _e201 = escape_1;
        let _e202 = spacing;
        let _e206 = (*old);
        let _e207 = escape_1;
        offsets[2i] = select(_e207, _e206, vec3((length((_e201 / _e202)) >= 0.45f)));
    }
    workgroupBarrier();
    let _e211 = lane;
    i_8 = _e211;
    loop {
        let _e212 = i_8;
        if (_e212 < 384u) {
            let _e214 = i_8;
            param_86 = _e214;
            let _e215 = (*level_7);
            param_87 = _e215;
            let _e216 = (*logical_2);
            param_88 = _e216;
            let _e217 = (*slots_2);
            param_89 = _e217;
            findRequired_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b((&param_86), (&param_87), (&param_88), (&param_89));
            continue;
        } else {
            break;
        }
        continuing {
            let _e218 = i_8;
            i_8 = (_e218 + 128u);
        }
    }
    workgroupBarrier();
    let _e220 = lane;
    if (_e220 == 0u) {
        findTargets_u0028_();
    }
    workgroupBarrier();
    let _e222 = choose;
    param_90 = _e222;
    let _e223 = ddgiUniform_u0028_u1_u003b((&param_90));
    if (_e223 != 0u) {
        let _e225 = lane;
        if (_e225 < 2u) {
            let _e227 = lane;
            let _e229 = target_[_e227];
            w_4 = _e229;
            let _e230 = (*old);
            offset_1 = _e230;
            let _e231 = w_4;
            if (_e231 != 0u) {
                let _e233 = w_4;
                let _e236 = unnamed_2.rows[_e233];
                pt_2 = bitcast<vec3<f32>>(_e236.xyz);
                let _e239 = w_4;
                let _e243 = unnamed_2.rows[(_e239 + 1u)];
                n = bitcast<vec3<f32>>(_e243.xyz);
                let _e246 = (*inset_2);
                let _e248 = pt_2;
                param_91 = _e248;
                let _e249 = n;
                param_92 = _e249;
                param_93 = (2f * _e246);
                let _e250 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_91), (&param_92), (&param_93), (&param_94));
                let _e251 = param_94;
                back_4 = _e251;
                gap = (_e250 * 0.5f);
                let _e253 = pt_2;
                let _e254 = n;
                let _e255 = gap;
                let _e258 = anchor;
                param_95 = ((_e253 + (_e254 * _e255)) - _e258);
                let _e260 = boundOffset_u0028_vf3_u003b((&param_95));
                offset_1 = _e260;
            }
            let _e261 = lane;
            let _e263 = offset_1;
            offsets[(3u + _e261)] = _e263;
        }
        workgroupBarrier();
        let _e265 = lane;
        k_4 = (1u + (_e265 / 32u));
        let _e268 = k_4;
        param_96 = _e268;
        let _e269 = duplicate_u0028_u1_u003b((&param_96));
        test_1 = !(_e269);
        let _e271 = test_1;
        if _e271 {
            let _e272 = lane;
            let _e273 = k_4;
            let _e274 = lane;
            let _e277 = offsets[_e273];
            param_97 = _e277;
            param_98 = (_e274 % 32u);
            let _e278 = observe_u0028_vf3_u003b_u1_u003b((&param_97), (&param_98));
            observations[_e272] = _e278;
        }
        workgroupBarrier();
        let _e280 = lane;
        if ((_e280 % 32u) == 0u) {
            let _e283 = test_1;
            if _e283 {
                let _e284 = k_4;
                param_99 = _e284;
                let _e285 = lane;
                param_100 = _e285;
                let _e286 = (*inset_2);
                param_101 = _e286;
                let _e287 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_99), (&param_100), (&param_101));
            } else {
                let _e288 = k_4;
                quality[_e288] = 0u;
            }
        }
        workgroupBarrier();
        let _e290 = lane;
        i_9 = _e290;
        loop {
            let _e291 = i_9;
            if (_e291 < 384u) {
                let _e293 = i_9;
                param_102 = _e293;
                score_u0028_u1_u003b((&param_102));
                continue;
            } else {
                break;
            }
            continuing {
                let _e294 = i_9;
                i_9 = (_e294 + 128u);
            }
        }
    }
    let _e296 = sdfUnknown;
    if _e296 {
        let _e297 = atomicOr((&incomplete), 1u);
    }
    workgroupBarrier();
    let _e298 = lane;
    if (_e298 == 0u) {
        let _e300 = atomicLoad((&incomplete));
        if (_e300 != 0u) {
            let _e302 = at_1;
            unnamed_2.rows[_e302][3u] = 0u;
            let _e306 = at_1;
            unnamed_2.rows[(_e306 + 1u)][0u] = 1u;
        } else {
            let _e311 = choose;
            if (_e311 != 0u) {
                let _e313 = at_1;
                param_103 = _e313;
                commitBest_u0028_u1_u003b((&param_103));
            }
        }
    }
    return;
}

fn touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, v_7: ptr<function, vec3<f32>>) -> bool {
    let _e107 = anchor;
    let _e108 = (*center);
    let _e111 = (*u_2);
    let _e113 = (*v_7);
    let _e116 = spacing;
    return all((abs((_e107 - _e108)) <= ((abs(_e111) + abs(_e113)) + (_e116 * 2f))));
}

fn geometryChanged_u0028_() -> bool {
    var oldCount: u32;
    var i_10: u32;
    var at_2: u32;
    var p_8: Panel;
    var c_4: vec3<f32>;
    var u_3: vec3<f32>;
    var v_8: vec3<f32>;
    var param_104: vec3<f32>;
    var param_105: vec3<f32>;
    var param_106: vec3<f32>;
    var param_107: vec3<f32>;
    var param_108: vec3<f32>;
    var param_109: vec3<f32>;
    var phi_2239_: bool;
    var phi_2248_: bool;
    var phi_2257_: bool;
    var phi_2273_: bool;
    var phi_2295_: bool;
    var phi_2296_: bool;

    let _e120 = unnamed_2.rows[3i][0u];
    oldCount = min(_e120, 8u);
    i_10 = 0u;
    loop {
        let _e122 = i_10;
        let _e123 = panelCount_u0028_();
        let _e124 = oldCount;
        if (_e122 < max(_e123, _e124)) {
            let _e127 = i_10;
            at_2 = (4u + (3u * _e127));
            let _e130 = i_10;
            let _e133 = unnamed.panels[_e130];
            p_8.center = _e133.center;
            p_8.u = _e133.u;
            p_8.v = _e133.v;
            p_8.radiance = _e133.radiance;
            let _e142 = at_2;
            let _e145 = unnamed_2.rows[_e142];
            c_4 = bitcast<vec3<f32>>(_e145.xyz);
            let _e148 = at_2;
            let _e152 = unnamed_2.rows[(_e148 + 1u)];
            u_3 = bitcast<vec3<f32>>(_e152.xyz);
            let _e155 = at_2;
            let _e159 = unnamed_2.rows[(_e155 + 2u)];
            v_8 = bitcast<vec3<f32>>(_e159.xyz);
            let _e162 = i_10;
            let _e163 = panelCount_u0028_();
            let _e165 = i_10;
            let _e166 = oldCount;
            let _e168 = ((_e162 < _e163) && (_e165 < _e166));
            phi_2239_ = _e168;
            if _e168 {
                let _e170 = p_8.center;
                let _e172 = c_4;
                phi_2239_ = all((_e170.xyz == _e172));
            }
            let _e176 = phi_2239_;
            phi_2248_ = _e176;
            if _e176 {
                let _e178 = p_8.u;
                let _e180 = u_3;
                phi_2248_ = all((_e178.xyz == _e180));
            }
            let _e184 = phi_2248_;
            phi_2257_ = _e184;
            if _e184 {
                let _e186 = p_8.v;
                let _e188 = v_8;
                phi_2257_ = all((_e186.xyz == _e188));
            }
            let _e192 = phi_2257_;
            if _e192 {
                continue;
            }
            let _e193 = i_10;
            let _e194 = oldCount;
            let _e195 = (_e193 < _e194);
            phi_2273_ = _e195;
            if _e195 {
                let _e196 = c_4;
                param_104 = _e196;
                let _e197 = u_3;
                param_105 = _e197;
                let _e198 = v_8;
                param_106 = _e198;
                let _e199 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_104), (&param_105), (&param_106));
                phi_2273_ = _e199;
            }
            let _e201 = phi_2273_;
            phi_2296_ = _e201;
            if !(_e201) {
                let _e203 = i_10;
                let _e204 = panelCount_u0028_();
                let _e205 = (_e203 < _e204);
                phi_2295_ = _e205;
                if _e205 {
                    let _e207 = p_8.center;
                    param_107 = _e207.xyz;
                    let _e210 = p_8.u;
                    param_108 = _e210.xyz;
                    let _e213 = p_8.v;
                    param_109 = _e213.xyz;
                    let _e215 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_107), (&param_108), (&param_109));
                    phi_2295_ = _e215;
                }
                let _e217 = phi_2295_;
                phi_2296_ = _e217;
            }
            let _e219 = phi_2296_;
            if _e219 {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e220 = i_10;
            i_10 = (_e220 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn nanBits_u0028_vf4_u003b(v_9: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e105 = (*v_9);
    return ((bitcast<vec4<u32>>(_e105) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_10: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e105 = (*v_10);
    return ((bitcast<vec4<u32>>(_e105) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_110: vec4<f32>;
    var param_111: vec4<f32>;
    var param_112: vec4<f32>;
    var phi_486_: bool;
    var phi_493_: bool;
    var phi_502_: bool;
    var phi_511_: bool;
    var phi_521_: bool;

    let _e108 = unnamed.stepLimit;
    let _e110 = all((_e108 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_486_ = _e110;
    if _e110 {
        let _e112 = unnamed.stepLimit;
        param_110 = _e112;
        let _e113 = infiniteBits_u0028_vf4_u003b((&param_110));
        phi_486_ = !(any(_e113));
    }
    let _e117 = phi_486_;
    phi_493_ = _e117;
    if _e117 {
        let _e120 = unnamed.originBias[3u];
        phi_493_ = (_e120 > 0f);
    }
    let _e123 = phi_493_;
    phi_502_ = _e123;
    if _e123 {
        let _e125 = unnamed.originBias;
        param_111 = _e125;
        let _e126 = nanBits_u0028_vf4_u003b((&param_111));
        phi_502_ = !(any(_e126));
    }
    let _e130 = phi_502_;
    phi_511_ = _e130;
    if _e130 {
        let _e132 = unnamed.originBias;
        param_112 = _e132;
        let _e133 = infiniteBits_u0028_vf4_u003b((&param_112));
        phi_511_ = !(any(_e133));
    }
    let _e137 = phi_511_;
    phi_521_ = _e137;
    if _e137 {
        let _e140 = unnamed.stepLimit[3u];
        let _e143 = unnamed.originBias[3u];
        phi_521_ = (_e140 > (_e143 * 0.004f));
    }
    let _e147 = phi_521_;
    return _e147;
}

fn schedule_u0028_u1_u003b_u1_u003b_vi3_u003b(probe_1: ptr<function, u32>, slots_3: ptr<function, u32>, logical_3: ptr<function, vec3<i32>>) {
    var param_113: u32;
    var at_3: u32;
    var param_114: u32;
    var level_8: u32;
    var grid_1: vec4<f32>;
    var param_115: u32;
    var param_116: u32;
    var param_117: u32;
    var param_118: vec3<f32>;
    var param_119: vec3<f32>;
    var param_120: f32;
    var origin_1: vec3<f32>;
    var translation: vec3<f32>;
    var param_121: u32;
    var param_122: vec3<f32>;
    var absolute_1: vec3<i32>;
    var parity: u32;
    var border: u32;
    var k_5: u32;
    var fresh: bool;
    var activeState: u32;
    var old_1: vec3<f32>;
    var param_123: vec3<f32>;
    var phi_3114_: bool;
    var phi_3135_: bool;
    var phi_3147_: bool;
    var phi_3148_: bool;
    var phi_3179_: bool;
    var phi_3186_: bool;
    var phi_3193_: bool;
    var phi_3200_: bool;
    var phi_3233_: bool;
    var phi_3319_: bool;
    var phi_3320_: bool;
    var phi_3331_: bool;
    var phi_3336_: bool;
    var phi_3357_: bool;
    var phi_3387_: bool;
    var phi_3409_: bool;

    let _e130 = (*probe_1);
    let _e131 = (*slots_3);
    let _e132 = (_e130 >= _e131);
    phi_3114_ = _e132;
    if !(_e132) {
        let _e134 = (*slots_3);
        param_113 = _e134;
        let _e135 = proposal_u0028_u1_u003b((&param_113));
        phi_3114_ = (_e135 > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows)))));
    }
    let _e142 = phi_3114_;
    if _e142 {
        return;
    }
    let _e143 = (*probe_1);
    param_114 = _e143;
    let _e144 = proposal_u0028_u1_u003b((&param_114));
    at_3 = _e144;
    let _e145 = (*probe_1);
    let _e146 = levelSize_u0028_();
    level_8 = (_e145 / _e146);
    let _e148 = at_3;
    unnamed_2.rows[_e148][3u] = 0u;
    let _e152 = level_8;
    let _e153 = (_e152 > 1u);
    phi_3135_ = _e153;
    if !(_e153) {
        let _e155 = validGrid_u0028_();
        phi_3135_ = !(_e155);
    }
    let _e158 = phi_3135_;
    phi_3148_ = _e158;
    if !(_e158) {
        let _e162 = unnamed.frame[3u];
        let _e163 = (_e162 != 0u);
        phi_3147_ = _e163;
        if _e163 {
            let _e166 = unnamed.frame[1u];
            phi_3147_ = (_e166 == 0u);
        }
        let _e169 = phi_3147_;
        phi_3148_ = _e169;
    }
    let _e171 = phi_3148_;
    if _e171 {
        return;
    }
    let _e172 = level_8;
    param_115 = _e172;
    let _e173 = levelStep_u0028_u1_u003b((&param_115));
    grid_1 = _e173;
    let _e174 = grid_1;
    spacing = _e174.xyz;
    let _e177 = grid_1[3u];
    traceLimit = _e177;
    let _e178 = (*probe_1);
    param_116 = _e178;
    let _e179 = gridPosition_u0028_u1_u003b((&param_116));
    anchor = _e179;
    let _e180 = level_8;
    param_117 = _e180;
    let _e181 = levelOrigin_u0028_u1_u003b((&param_117));
    eps = (_e181.w * 0.004f);
    let _e184 = anchor;
    param_118 = _e184;
    let _e185 = finite3_u0028_vf3_u003b((&param_118));
    let _e186 = !(_e185);
    phi_3179_ = _e186;
    if !(_e186) {
        let _e188 = spacing;
        param_119 = _e188;
        let _e189 = finite3_u0028_vf3_u003b((&param_119));
        phi_3179_ = !(_e189);
    }
    let _e192 = phi_3179_;
    phi_3186_ = _e192;
    if !(_e192) {
        let _e194 = spacing;
        phi_3186_ = any((_e194 <= vec3<f32>(0f, 0f, 0f)));
    }
    let _e198 = phi_3186_;
    phi_3193_ = _e198;
    if !(_e198) {
        let _e200 = eps;
        phi_3193_ = !((_e200 > 0f));
    }
    let _e204 = phi_3193_;
    phi_3200_ = _e204;
    if !(_e204) {
        let _e206 = eps;
        param_120 = _e206;
        let _e207 = infiniteBits_u0028_f1_u003b((&param_120));
        phi_3200_ = _e207;
    }
    let _e209 = phi_3200_;
    if _e209 {
        return;
    }
    let _e210 = level_8;
    let _e213 = unnamed_2.rows[_e210];
    origin_1 = bitcast<vec3<f32>>(_e213.xyz);
    let _e216 = level_8;
    param_121 = _e216;
    let _e217 = levelOrigin_u0028_u1_u003b((&param_121));
    let _e219 = origin_1;
    let _e221 = spacing;
    translation = round(((_e217.xyz - _e219) / _e221));
    let _e224 = translation;
    param_122 = _e224;
    let _e225 = finite3_u0028_vf3_u003b((&param_122));
    let _e226 = !(_e225);
    phi_3233_ = _e226;
    if !(_e226) {
        let _e228 = translation;
        phi_3233_ = any((abs(_e228) > vec3<f32>(4194304f, 4194304f, 4194304f)));
    }
    let _e233 = phi_3233_;
    if _e233 {
        return;
    }
    let _e234 = translation;
    let _e236 = (*logical_3);
    absolute_1 = (vec3<i32>(_e234) + _e236);
    let _e239 = absolute_1[0u];
    let _e243 = absolute_1[1u];
    let _e249 = absolute_1[2u];
    parity = ((bitcast<u32>((_e239 & 1i)) + (2u * bitcast<u32>((_e243 & 1i)))) + (4u * bitcast<u32>((_e249 & 1i))));
    border = 0u;
    k_5 = 0u;
    loop {
        let _e254 = k_5;
        if (_e254 < 3u) {
            let _e256 = k_5;
            let _e258 = (*logical_3)[_e256];
            if (_e258 == 0i) {
                let _e260 = k_5;
                let _e264 = border;
                border = (_e264 | (1u << bitcast<u32>((2u * _e260))));
            }
            let _e266 = k_5;
            let _e268 = (*logical_3)[_e266];
            let _e269 = gridSize_u0028_();
            let _e270 = k_5;
            if (_e268 == (bitcast<i32>(select(select(_e269[0u], _e269[1u], (1u == _e270)), _e269[2u], (2u == _e270))) - 1i)) {
                let _e284 = k_5;
                let _e288 = border;
                border = (_e288 | (2u << bitcast<u32>((2u * _e284))));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e290 = k_5;
            k_5 = (_e290 + bitcast<u32>(1i));
        }
    }
    let _e295 = unnamed.frame[0u];
    fresh = (_e295 == 0u);
    let _e297 = fresh;
    phi_3320_ = _e297;
    if !(_e297) {
        let _e299 = (*probe_1);
        let _e304 = (_e299 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
        phi_3319_ = _e304;
        if _e304 {
            let _e305 = (*probe_1);
            let _e308 = unnamed.plan[_e305];
            phi_3319_ = ((_e308 & 2147483648u) != 0u);
        }
        let _e312 = phi_3319_;
        phi_3320_ = _e312;
    }
    let _e314 = phi_3320_;
    fresh = _e314;
    let _e315 = fresh;
    phi_3331_ = _e315;
    if !(_e315) {
        let _e317 = border;
        let _e318 = at_3;
        let _e323 = unnamed_2.rows[(_e318 + 1u)][1u];
        phi_3331_ = (_e317 != _e323);
    }
    let _e326 = phi_3331_;
    phi_3336_ = _e326;
    if !(_e326) {
        let _e328 = geometryChanged_u0028_();
        phi_3336_ = _e328;
    }
    let _e330 = phi_3336_;
    if _e330 {
        let _e331 = at_3;
        unnamed_2.rows[(_e331 + 1u)][0u] = 1u;
    }
    let _e336 = at_3;
    let _e338 = border;
    unnamed_2.rows[(_e336 + 1u)][1u] = _e338;
    let _e342 = fresh;
    let _e343 = !(_e342);
    phi_3357_ = _e343;
    if _e343 {
        let _e344 = (*probe_1);
        let _e350 = unnamed_3.atlas[((_e344 * 321u) + 320u)][3u];
        phi_3357_ = (_e350 > 0f);
    }
    let _e353 = phi_3357_;
    activeState = select(0u, 1u, _e353);
    let _e355 = activeState;
    let _e356 = at_3;
    let _e361 = unnamed_2.rows[(_e356 + 1u)][2u];
    if (_e355 != _e361) {
        let _e363 = at_3;
        unnamed_2.rows[_e363][3u] = 2u;
    }
    let _e367 = at_3;
    let _e369 = activeState;
    unnamed_2.rows[(_e367 + 1u)][2u] = _e369;
    let _e373 = parity;
    let _e376 = unnamed.frame[0u];
    let _e378 = (_e373 != (_e376 & 7u));
    phi_3387_ = _e378;
    if !(_e378) {
        let _e380 = at_3;
        let _e385 = unnamed_2.rows[(_e380 + 1u)][0u];
        phi_3387_ = (_e385 == 0u);
    }
    let _e388 = phi_3387_;
    if _e388 {
        return;
    }
    let _e389 = at_3;
    unnamed_2.rows[(_e389 + 1u)][0u] = 0u;
    let _e394 = (*probe_1);
    let _e399 = unnamed_3.atlas[((_e394 * 321u) + 320u)];
    old_1 = _e399.xyz;
    let _e401 = fresh;
    phi_3409_ = _e401;
    if !(_e401) {
        let _e403 = old_1;
        param_123 = _e403;
        let _e404 = finite3_u0028_vf3_u003b((&param_123));
        phi_3409_ = !(_e404);
    }
    let _e407 = phi_3409_;
    if _e407 {
        old_1 = vec3<f32>(0f, 0f, 0f);
    }
    let _e408 = (*logical_3);
    cellCoord = _e408;
    let _e409 = absolute_1;
    lattice = _e409;
    let _e410 = old_1;
    previousOffset = _e410;
    let _e411 = (*probe_1);
    requested = (_e411 + 1u);
    return;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var depth: u32;
    var level_9: u32;
    var slots_4: u32;
    var lane_1: u32;
    var block: vec3<i32>;
    var logical_4: vec3<i32>;
    var param_124: u32;
    var param_125: vec3<i32>;
    var param_126: vec3<u32>;
    var param_127: u32;
    var param_128: u32;
    var param_129: u32;
    var param_130: vec3<i32>;
    var param_131: u32;
    var probe_2: u32;
    var param_132: u32;
    var param_133: u32;
    var param_134: u32;
    var param_135: u32;
    var param_136: u32;
    var param_137: u32;
    var param_138: u32;
    var param_139: u32;
    var param_140: vec3<i32>;
    var param_141: vec3<i32>;
    var param_142: vec3<f32>;
    var param_143: f32;
    var phi_3446_: bool;
    var phi_3447_: bool;

    sdfUnknown = false;
    let _e131 = gridSize_u0028_();
    depth = ((_e131.z + 1u) / 2u);
    let _e136 = gl_WorkGroupIDArg[2u];
    let _e137 = depth;
    level_9 = (_e136 / _e137);
    let _e139 = level_9;
    let _e140 = (_e139 > 1u);
    phi_3447_ = _e140;
    if !(_e140) {
        let _e142 = level_9;
        let _e143 = (_e142 != 0u);
        phi_3446_ = _e143;
        if _e143 {
            let _e146 = unnamed.frame[3u];
            phi_3446_ = (_e146 == 0u);
        }
        let _e149 = phi_3446_;
        phi_3447_ = _e149;
    }
    let _e151 = phi_3447_;
    if _e151 {
        return;
    }
    slots_4 = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e157 = gl_LocalInvocationIndex_1;
    lane_1 = _e157;
    let _e158 = lane_1;
    if (_e158 == 0u) {
        requested = 0u;
    }
    workgroupBarrier();
    let _e160 = lane_1;
    if (_e160 < 8u) {
        let _e162 = gl_WorkGroupIDArg;
        let _e164 = bitcast<vec2<i32>>(_e162.xy);
        let _e166 = gl_WorkGroupIDArg[2u];
        let _e167 = depth;
        block = vec3<i32>(_e164.x, _e164.y, bitcast<i32>((_e166 % _e167)));
        let _e173 = block;
        let _e176 = lane_1;
        param_124 = _e176;
        let _e177 = corner_u0028_u1_u003b((&param_124));
        logical_4 = ((vec3(2i) * _e173) + _e177);
        let _e179 = logical_4;
        param_125 = _e179;
        let _e180 = inGrid_u0028_vi3_u003b((&param_125));
        if _e180 {
            let _e181 = logical_4;
            param_126 = bitcast<vec3<u32>>(_e181);
            let _e183 = level_9;
            param_127 = _e183;
            let _e184 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_126), (&param_127));
            param_128 = _e184;
            let _e185 = slots_4;
            param_129 = _e185;
            let _e186 = logical_4;
            param_130 = _e186;
            schedule_u0028_u1_u003b_u1_u003b_vi3_u003b((&param_128), (&param_129), (&param_130));
        }
    }
    workgroupBarrier();
    let _e187 = requested;
    param_131 = _e187;
    let _e188 = ddgiUniform_u0028_u1_u003b((&param_131));
    if (_e188 == 0u) {
        return;
    }
    let _e190 = requested;
    probe_2 = (_e190 - 1u);
    let _e192 = level_9;
    param_132 = _e192;
    let _e193 = levelStep_u0028_u1_u003b((&param_132));
    spacing = _e193.xyz;
    let _e195 = level_9;
    param_133 = _e195;
    let _e196 = levelStep_u0028_u1_u003b((&param_133));
    traceLimit = _e196.w;
    let _e198 = probe_2;
    param_134 = _e198;
    let _e199 = gridPosition_u0028_u1_u003b((&param_134));
    anchor = _e199;
    let _e200 = level_9;
    param_135 = _e200;
    let _e201 = levelOrigin_u0028_u1_u003b((&param_135));
    eps = (_e201.w * 0.004f);
    let _e204 = level_9;
    param_136 = _e204;
    let _e205 = levelOrigin_u0028_u1_u003b((&param_136));
    let _e206 = probe_2;
    param_137 = _e206;
    let _e207 = level_9;
    param_138 = _e207;
    let _e208 = slots_4;
    param_139 = _e208;
    let _e209 = cellCoord;
    param_140 = _e209;
    let _e210 = lattice;
    param_141 = _e210;
    let _e211 = previousOffset;
    param_142 = _e211;
    param_143 = _e205.w;
    place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b((&param_137), (&param_138), (&param_139), (&param_140), (&param_141), (&param_142), (&param_143));
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    main_1(gl_WorkGroupID);
}
