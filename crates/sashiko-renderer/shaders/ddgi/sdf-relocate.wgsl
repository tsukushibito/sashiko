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
    var phi_2789_: bool;
    var phi_2811_: bool;
    var phi_2825_: bool;
    var phi_2826_: bool;

    best = -1f;
    bestClear = false;
    let _e114 = offsets[0i];
    chosen = _e114;
    k = 0u;
    loop {
        let _e115 = k;
        if (_e115 < 5u) {
            let _e117 = k;
            let _e119 = quality[_e117];
            if ((_e119 & 1u) == 0u) {
                continue;
            }
            sum = 0f;
            c = 0u;
            loop {
                let _e122 = c;
                if (_e122 < 8u) {
                    i = 0u;
                    loop {
                        let _e124 = i;
                        let _e125 = c;
                        let _e128 = ranges[_e125][1u];
                        if (_e124 < _e128) {
                            let _e130 = c;
                            let _e132 = i;
                            index = ((48u * _e130) + _e132);
                            let _e134 = index;
                            let _e136 = seen[_e134];
                            let _e137 = k;
                            if ((_e136 & (1u << bitcast<u32>(_e137))) != 0u) {
                                let _e142 = index;
                                let _e144 = surface[_e142];
                                let _e148 = unnamed_2.rows[_e144][3u];
                                let _e150 = sum;
                                sum = (_e150 + bitcast<f32>(_e148));
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e152 = i;
                            i = (_e152 + bitcast<u32>(1i));
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e155 = c;
                    c = (_e155 + bitcast<u32>(1i));
                }
            }
            let _e158 = k;
            let _e160 = quality[_e158];
            clear = ((_e160 & 2u) != 0u);
            let _e163 = best;
            let _e164 = (_e163 < 0f);
            phi_2789_ = _e164;
            if !(_e164) {
                let _e166 = clear;
                let _e167 = bestClear;
                phi_2789_ = (_e166 && !(_e167));
            }
            let _e171 = phi_2789_;
            better = _e171;
            let _e172 = clear;
            let _e173 = bestClear;
            if (_e172 == _e173) {
                let _e175 = sum;
                let _e176 = best;
                let _e177 = (_e175 > _e176);
                phi_2826_ = _e177;
                if !(_e177) {
                    let _e179 = sum;
                    let _e180 = best;
                    let _e181 = (_e179 == _e180);
                    phi_2811_ = _e181;
                    if _e181 {
                        let _e182 = chosen;
                        let _e184 = offsets[0i];
                        phi_2811_ = any((_e182 != _e184));
                    }
                    let _e188 = phi_2811_;
                    phi_2825_ = _e188;
                    if _e188 {
                        let _e189 = k;
                        let _e191 = offsets[_e189];
                        let _e192 = spacing;
                        let _e195 = chosen;
                        let _e196 = spacing;
                        phi_2825_ = (length((_e191 / _e192)) < length((_e195 / _e196)));
                    }
                    let _e201 = phi_2825_;
                    phi_2826_ = _e201;
                }
                let _e203 = phi_2826_;
                better = _e203;
            }
            let _e204 = better;
            if _e204 {
                let _e205 = sum;
                best = _e205;
                let _e206 = clear;
                bestClear = _e206;
                let _e207 = k;
                let _e209 = offsets[_e207];
                chosen = _e209;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e210 = k;
            k = (_e210 + bitcast<u32>(1i));
        }
    }
    let _e213 = chosen;
    let _e215 = offsets[0i];
    if any((_e213 != _e215)) {
        let _e218 = (*at);
        let _e219 = chosen;
        let _e220 = bitcast<vec3<u32>>(_e219);
        unnamed_2.rows[_e218] = vec4<u32>(_e220.x, _e220.y, _e220.z, 1u);
    }
    return;
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e107 = (*turn)[0u];
    if _e107 {
        let _e108 = (*v);
        local = _e108.yzx;
    } else {
        let _e111 = (*turn)[1u];
        if _e111 {
            let _e112 = (*v);
            local_1 = _e112.zxy;
        } else {
            let _e114 = (*v);
            local_1 = _e114;
        }
        let _e115 = local_1;
        local = _e115;
    }
    let _e116 = local;
    return _e116;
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
    var phi_681_: bool;
    var phi_682_: bool;

    let _e120 = (*a);
    let _e121 = (*p);
    param = (_e120 - _e121);
    let _e123 = (*turn_1);
    param_1 = _e123;
    let _e124 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e124;
    let _e125 = (*b);
    let _e126 = (*p);
    param_2 = (_e125 - _e126);
    let _e128 = (*turn_1);
    param_3 = _e128;
    let _e129 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e129;
    let _e130 = (*c_1);
    let _e131 = (*p);
    param_4 = (_e130 - _e131);
    let _e133 = (*turn_1);
    param_5 = _e133;
    let _e134 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c_1) = _e134;
    let _e135 = (*a);
    let _e137 = (*s);
    let _e139 = (*a)[2u];
    u = (_e135.xy - (_e137 * _e139));
    let _e142 = (*b);
    let _e144 = (*s);
    let _e146 = (*b)[2u];
    v_1 = (_e142.xy - (_e144 * _e146));
    let _e149 = (*c_1);
    let _e151 = (*s);
    let _e153 = (*c_1)[2u];
    w = (_e149.xy - (_e151 * _e153));
    let _e157 = v_1[0u];
    let _e159 = w[1u];
    let _e162 = v_1[1u];
    let _e164 = w[0u];
    let _e168 = w[0u];
    let _e170 = u[1u];
    let _e173 = w[1u];
    let _e175 = u[0u];
    let _e179 = u[0u];
    let _e181 = v_1[1u];
    let _e184 = u[1u];
    let _e186 = v_1[0u];
    bary = vec3<f32>(((_e157 * _e159) - (_e162 * _e164)), ((_e168 * _e170) - (_e173 * _e175)), ((_e179 * _e181) - (_e184 * _e186)));
    let _e191 = bary[0u];
    let _e193 = bary[1u];
    let _e196 = bary[2u];
    det = ((_e191 + _e193) + _e196);
    let _e198 = det;
    let _e199 = (_e198 == 0f);
    phi_682_ = _e199;
    if !(_e199) {
        let _e201 = bary;
        let _e203 = any((_e201 < vec3<f32>(0f, 0f, 0f)));
        phi_681_ = _e203;
        if _e203 {
            let _e204 = bary;
            phi_681_ = any((_e204 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e208 = phi_681_;
        phi_682_ = _e208;
    }
    let _e210 = phi_682_;
    if _e210 {
        return -1f;
    }
    let _e211 = bary;
    let _e213 = (*a)[2u];
    let _e215 = (*b)[2u];
    let _e217 = (*c_1)[2u];
    let _e220 = det;
    let _e221 = (*dz);
    return (dot(_e211, vec3<f32>(_e213, _e215, _e217)) / (_e220 * _e221));
}

fn infiniteBits_u0028_vf3_u003b(v_2: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e103 = (*v_2);
    return ((bitcast<vec3<u32>>(_e103) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e103 = (*v_3);
    return ((bitcast<vec3<u32>>(_e103) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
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
    var phi_1304_: bool;
    var phi_1382_: bool;
    var phi_1461_: bool;
    var phi_1508_: bool;

    let _e183 = (*limit);
    (*best_1) = _e183;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.scene))));
    let _e188 = size;
    if (_e188 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e190 = size;
    let _e194 = unnamed_1.scene[(_e190 - 1u)];
    footer = bitcast<vec4<u32>>(_e194);
    let _e197 = footer[0u];
    let _e198 = (_e197 == 0u);
    phi_738_ = _e198;
    if !(_e198) {
        let _e201 = footer[0u];
        phi_738_ = (_e201 > 64u);
    }
    let _e204 = phi_738_;
    phi_748_ = _e204;
    if !(_e204) {
        let _e206 = size;
        let _e208 = footer[0u];
        phi_748_ = (_e206 <= (4u * _e208));
    }
    let _e212 = phi_748_;
    phi_757_ = _e212;
    if !(_e212) {
        let _e215 = footer[1u];
        let _e216 = size;
        phi_757_ = (_e215 > (_e216 / 2u));
    }
    let _e220 = phi_757_;
    phi_765_ = _e220;
    if !(_e220) {
        let _e223 = footer[2u];
        phi_765_ = (_e223 != 826688595u);
    }
    let _e226 = phi_765_;
    if _e226 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e227 = size;
    let _e230 = footer[0u];
    table = ((_e227 - 1u) - (4u * _e230));
    instance = 0u;
    loop {
        let _e233 = instance;
        let _e235 = footer[0u];
        if (_e233 < _e235) {
            let _e237 = table;
            let _e238 = instance;
            row = (_e237 + (4u * _e238));
            let _e241 = row;
            let _e244 = unnamed_1.scene[_e241];
            h = bitcast<vec4<u32>>(_e244);
            let _e246 = row;
            let _e250 = unnamed_1.scene[(_e246 + 1u)];
            r0_ = _e250;
            let _e251 = row;
            let _e255 = unnamed_1.scene[(_e251 + 2u)];
            r1_ = _e255;
            let _e256 = row;
            let _e260 = unnamed_1.scene[(_e256 + 3u)];
            r2_ = _e260;
            let _e261 = r0_;
            if all((_e261.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e265 = r0_;
            let _e266 = _e265.xyz;
            let _e267 = r1_;
            let _e268 = _e267.xyz;
            let _e269 = r2_;
            let _e270 = _e269.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e266.x, _e266.y, _e266.z), vec3<f32>(_e268.x, _e268.y, _e268.z), vec3<f32>(_e270.x, _e270.y, _e270.z));
            let _e284 = (*origin);
            let _e285 = axes;
            let _e288 = r0_[3u];
            let _e290 = r1_[3u];
            let _e292 = r2_[3u];
            p_1 = ((_e284 * _e285) + vec3<f32>(_e288, _e290, _e292));
            let _e295 = (*direction);
            let _e296 = axes;
            d = (_e295 * _e296);
            let _e299 = h[0u];
            let _e300 = size;
            let _e302 = (_e299 >= (_e300 - 3u));
            phi_870_ = _e302;
            if !(_e302) {
                let _e305 = h[2u];
                let _e306 = size;
                phi_870_ = (_e305 >= _e306);
            }
            let _e309 = phi_870_;
            phi_878_ = _e309;
            if !(_e309) {
                let _e312 = h[3u];
                let _e313 = size;
                phi_878_ = (_e312 >= _e313);
            }
            let _e316 = phi_878_;
            phi_887_ = _e316;
            if !(_e316) {
                let _e319 = h[1u];
                let _e321 = footer[1u];
                phi_887_ = (_e319 >= _e321);
            }
            let _e324 = phi_887_;
            if _e324 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e326 = h[0u];
            let _e330 = unnamed_1.scene[(_e326 + 1u)];
            grid = _e330;
            let _e332 = h[0u];
            let _e336 = unnamed_1.scene[(_e332 + 2u)];
            dims = bitcast<vec4<u32>>(_e336);
            let _e339 = grid[3u];
            width = _e339;
            let _e340 = p_1;
            let _e341 = grid;
            let _e344 = width;
            start = ((_e340 - _e341.xyz) / vec3(_e344));
            let _e347 = width;
            let _e349 = !((_e347 > 0f));
            phi_926_ = _e349;
            if !(_e349) {
                let _e351 = start;
                param_6 = _e351;
                let _e352 = nanBits_u0028_vf3_u003b((&param_6));
                phi_926_ = any(_e352);
            }
            let _e355 = phi_926_;
            phi_934_ = _e355;
            if !(_e355) {
                let _e357 = start;
                param_7 = _e357;
                let _e358 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_934_ = any(_e358);
            }
            let _e361 = phi_934_;
            phi_942_ = _e361;
            if !(_e361) {
                let _e363 = d;
                param_8 = _e363;
                let _e364 = nanBits_u0028_vf3_u003b((&param_8));
                phi_942_ = any(_e364);
            }
            let _e367 = phi_942_;
            phi_950_ = _e367;
            if !(_e367) {
                let _e369 = d;
                param_9 = _e369;
                let _e370 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_950_ = any(_e370);
            }
            let _e373 = phi_950_;
            phi_959_ = _e373;
            if !(_e373) {
                let _e375 = dims;
                phi_959_ = any((_e375.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e380 = phi_959_;
            phi_969_ = _e380;
            if !(_e380) {
                let _e382 = dims;
                phi_969_ = any((_e382.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e387 = phi_969_;
            phi_981_ = _e387;
            if !(_e387) {
                let _e390 = dims[3u];
                let _e392 = footer[1u];
                let _e394 = h[1u];
                phi_981_ = (_e390 > (_e392 - _e394));
            }
            let _e398 = phi_981_;
            if _e398 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e399 = width;
            let _e401 = d;
            let _e402 = d;
            inv = (vec3(_e399) / select(_e401, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e402 == vec3<f32>(0f, 0f, 0f))));
            let _e406 = start;
            let _e408 = inv;
            nearT = (-(_e406) * _e408);
            let _e410 = dims;
            let _e413 = start;
            let _e415 = inv;
            farT = ((vec3<f32>(_e410.xyz) - _e413) * _e415);
            let _e417 = nearT;
            let _e418 = farT;
            first = min(_e417, _e418);
            let _e420 = nearT;
            let _e421 = farT;
            last = max(_e420, _e421);
            let _e423 = (*epsilon);
            let _e425 = first[0u];
            let _e427 = first[1u];
            let _e429 = first[2u];
            t = max(_e423, max(_e425, max(_e427, _e429)));
            let _e433 = (*best_1);
            let _e435 = last[0u];
            let _e437 = last[1u];
            let _e439 = last[2u];
            stop = min(_e433, min(_e435, min(_e437, _e439)));
            let _e443 = t;
            let _e444 = stop;
            if (_e443 >= _e444) {
                continue;
            }
            let _e446 = d;
            ad = abs(_e446);
            let _e449 = ad[0u];
            let _e451 = ad[1u];
            let _e452 = (_e449 > _e451);
            phi_1061_ = _e452;
            if _e452 {
                let _e454 = ad[0u];
                let _e456 = ad[2u];
                phi_1061_ = (_e454 > _e456);
            }
            let _e459 = phi_1061_;
            let _e461 = ad[1u];
            let _e463 = ad[0u];
            let _e464 = (_e461 >= _e463);
            phi_1074_ = _e464;
            if _e464 {
                let _e466 = ad[1u];
                let _e468 = ad[2u];
                phi_1074_ = (_e466 > _e468);
            }
            let _e471 = phi_1074_;
            turn_2 = vec2<bool>(_e459, _e471);
            let _e473 = d;
            param_10 = _e473;
            let _e474 = turn_2;
            param_11 = _e474;
            let _e475 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e475;
            let _e476 = aligned;
            let _e479 = aligned[2u];
            shear = (_e476.xy / vec2(_e479));
            let _e482 = d;
            let _e483 = d;
            norm2_ = dot(_e482, _e483);
            let _e486 = dims[0u];
            let _e489 = dims[1u];
            let _e492 = dims[2u];
            budget = (4u * (((4u + _e486) + _e489) + _e492));
            loop {
                let _e495 = t;
                let _e496 = stop;
                if (_e495 < _e496) {
                    let _e498 = budget;
                    budget = (_e498 - bitcast<u32>(1i));
                    if (_e498 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e502 = start;
                    let _e503 = d;
                    let _e504 = t;
                    let _e505 = width;
                    let _e509 = dims;
                    q = clamp((_e502 + (_e503 * (_e504 / _e505))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e509.xyz));
                    let _e513 = q;
                    param_12 = _e513;
                    let _e514 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e514) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e516 = q;
                    let _e517 = d;
                    lookup = (_e516 + (sign(_e517) * 0.0005f));
                    let _e521 = lookup;
                    let _e524 = dims;
                    cell = min(vec3<u32>(max(_e521, vec3<f32>(0f, 0f, 0f))), (_e524.xyz - vec3(1u)));
                    let _e530 = cell[0u];
                    let _e532 = dims[0u];
                    let _e534 = cell[1u];
                    let _e536 = dims[1u];
                    let _e538 = cell[2u];
                    index_1 = (_e530 + (_e532 * (_e534 + (_e536 * _e538))));
                    let _e544 = h[0u];
                    let _e546 = index_1;
                    slot = ((_e544 + 3u) + (_e546 / 2u));
                    let _e549 = slot;
                    let _e550 = size;
                    if (_e549 >= (_e550 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e553 = slot;
                    let _e556 = unnamed_1.scene[_e553];
                    pair = _e556;
                    let _e557 = index_1;
                    if ((_e557 & 1u) == 0u) {
                        let _e560 = pair;
                        local_2 = _e560.xy;
                    } else {
                        let _e562 = pair;
                        local_2 = _e562.zw;
                    }
                    let _e564 = local_2;
                    info = _e564;
                    let _e565 = q;
                    let _e566 = cell;
                    f = (_e565 - vec3<f32>(_e566));
                    let _e569 = f;
                    let _e572 = width;
                    off = ((_e569 - vec3(0.5f)) * _e572);
                    let _e575 = info[0u];
                    let _e577 = width;
                    radius = max(0f, (abs(_e575) - (0.001f * _e577)));
                    let _e581 = d;
                    let _e582 = off;
                    along = dot(_e581, _e582);
                    let _e584 = radius;
                    let _e585 = radius;
                    let _e587 = off;
                    let _e588 = off;
                    inside = ((_e584 * _e585) - dot(_e587, _e588));
                    let _e591 = inside;
                    if (_e591 > 0f) {
                        let _e593 = inside;
                        let _e594 = norm2_;
                        let _e596 = along;
                        let _e597 = along;
                        let _e601 = along;
                        let _e603 = norm2_;
                        local_3 = ((sqrt(((_e593 * _e594) + (_e596 * _e597))) - _e601) * (0.999995f / _e603));
                    } else {
                        local_3 = 0f;
                    }
                    let _e606 = local_3;
                    safe = _e606;
                    let _e607 = safe;
                    let _e608 = width;
                    if (_e607 > _e608) {
                        let _e610 = safe;
                        let _e611 = t;
                        t = (_e611 + _e610);
                        continue;
                    }
                    let _e614 = info[1u];
                    tagged = bitcast<u32>(_e614);
                    let _e616 = tagged;
                    begin = (_e616 & 2147483647u);
                    let _e618 = index_1;
                    if ((_e618 & 1u) == 0u) {
                        let _e622 = pair[3u];
                        local_4 = _e622;
                    } else {
                        let _e623 = slot;
                        let _e628 = unnamed_1.scene[(_e623 + 1u)][1u];
                        local_4 = _e628;
                    }
                    let _e629 = local_4;
                    end = (bitcast<u32>(_e629) & 2147483647u);
                    let _e632 = begin;
                    let _e633 = end;
                    let _e634 = (_e632 > _e633);
                    phi_1304_ = _e634;
                    if !(_e634) {
                        let _e636 = end;
                        let _e637 = size;
                        let _e639 = h[2u];
                        phi_1304_ = (_e636 > (4u * (_e637 - _e639)));
                    }
                    let _e644 = phi_1304_;
                    if _e644 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e645 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e645);
                    let _e647 = tagged;
                    let _e648 = begin;
                    if (_e647 != _e648) {
                        let _e650 = end;
                        let _e651 = begin;
                        if ((_e650 - _e651) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e654 = lookup;
                        let _e655 = cell;
                        child = min(vec3<u32>(max(((_e654 - vec3<f32>(_e655)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e662 = begin;
                        let _e664 = child[0u];
                        let _e667 = child[1u];
                        let _e671 = child[2u];
                        j = (((_e662 + _e664) + (4u * _e667)) + (16u * _e671));
                        let _e675 = h[2u];
                        let _e676 = j;
                        let _e679 = j;
                        let _e684 = unnamed_1.scene[(_e675 + (_e676 / 4u))][(_e679 % 4u)];
                        range = bitcast<u32>(_e684);
                        let _e686 = range;
                        lo = (_e686 & 65535u);
                        let _e688 = range;
                        hi = (_e688 >> bitcast<u32>(16u));
                        let _e691 = lo;
                        let _e693 = lo;
                        let _e694 = hi;
                        let _e696 = ((_e691 < 64u) || (_e693 > _e694));
                        phi_1382_ = _e696;
                        if !(_e696) {
                            let _e698 = hi;
                            let _e699 = end;
                            let _e700 = begin;
                            phi_1382_ = (_e698 > (_e699 - _e700));
                        }
                        let _e704 = phi_1382_;
                        if _e704 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e705 = begin;
                        let _e706 = hi;
                        end = (_e705 + _e706);
                        let _e708 = lo;
                        let _e709 = begin;
                        begin = (_e709 + _e708);
                        let _e711 = child;
                        let _e713 = boundary;
                        boundary = ((vec3<f32>(_e711) + _e713) * 0.25f);
                    }
                    let _e716 = boundary;
                    let _e717 = f;
                    let _e719 = inv;
                    let _e721 = d;
                    paths = select(((_e716 - _e717) * _e719), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e721 == vec3<f32>(0f, 0f, 0f)));
                    let _e724 = t;
                    let _e726 = paths[0u];
                    let _e728 = paths[1u];
                    let _e730 = paths[2u];
                    let _e735 = width;
                    exitT = ((_e724 + max(0f, min(_e726, min(_e728, _e730)))) + (_e735 * 0.00025f));
                    let _e738 = begin;
                    j_1 = _e738;
                    loop {
                        let _e739 = j_1;
                        let _e740 = end;
                        if (_e739 < _e740) {
                            let _e743 = h[2u];
                            let _e744 = j_1;
                            let _e747 = j_1;
                            let _e752 = unnamed_1.scene[(_e743 + (_e744 / 4u))][(_e747 % 4u)];
                            id = bitcast<u32>(_e752);
                            let _e754 = id;
                            let _e756 = dims[3u];
                            let _e757 = (_e754 >= _e756);
                            phi_1461_ = _e757;
                            if !(_e757) {
                                let _e759 = id;
                                let _e760 = size;
                                let _e762 = h[3u];
                                phi_1461_ = (_e759 >= ((_e760 - _e762) / 3u));
                            }
                            let _e767 = phi_1461_;
                            if _e767 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e769 = h[3u];
                            let _e770 = id;
                            a_1 = (_e769 + (3u * _e770));
                            let _e773 = a_1;
                            let _e774 = a_1;
                            let _e776 = a_1;
                            let _e778 = p_1;
                            param_13 = _e778;
                            let _e779 = turn_2;
                            param_14 = _e779;
                            let _e780 = shear;
                            param_15 = _e780;
                            let _e782 = aligned[2u];
                            param_16 = _e782;
                            let _e785 = unnamed_1.scene[_e773];
                            param_17 = _e785.xyz;
                            let _e789 = unnamed_1.scene[(_e774 + 1u)];
                            param_18 = _e789.xyz;
                            let _e793 = unnamed_1.scene[(_e776 + 2u)];
                            param_19 = _e793.xyz;
                            let _e795 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e795;
                            let _e796 = distance_;
                            let _e797 = (*epsilon);
                            let _e798 = (_e796 >= _e797);
                            phi_1508_ = _e798;
                            if _e798 {
                                let _e799 = distance_;
                                let _e800 = (*best_1);
                                phi_1508_ = (_e799 < _e800);
                            }
                            let _e803 = phi_1508_;
                            if _e803 {
                                let _e804 = (*anyHit);
                                if _e804 {
                                    let _e805 = j_1;
                                    end = _e805;
                                    let _e806 = t;
                                    stop = _e806;
                                    let _e808 = footer[0u];
                                    instance = _e808;
                                }
                                let _e809 = distance_;
                                (*best_1) = _e809;
                                let _e811 = h[1u];
                                let _e812 = id;
                                found = bitcast<i32>((_e811 + _e812));
                                let _e815 = axes;
                                sdfNormal = _e815;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e816 = j_1;
                            j_1 = (_e816 + bitcast<u32>(1i));
                        }
                    }
                    let _e819 = stop;
                    let _e820 = (*best_1);
                    stop = min(_e819, _e820);
                    let _e822 = exitT;
                    let _e823 = t;
                    let _e824 = safe;
                    t = max(_e822, (_e823 + _e824));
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
            let _e827 = instance;
            instance = (_e827 + bitcast<u32>(1i));
        }
    }
    let _e830 = found;
    return _e830;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_4: vec3<f32>;
    var normal: vec3<f32>;
    var denom: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_1616_: bool;

    let _e113 = (*light).u;
    u_1 = _e113.xyz;
    let _e116 = (*light).v;
    v_4 = _e116.xyz;
    let _e118 = u_1;
    let _e119 = v_4;
    normal = cross(_e118, _e119);
    let _e121 = normal;
    let _e122 = (*d_1);
    denom = dot(_e121, _e122);
    let _e124 = denom;
    if (_e124 == 0f) {
        let _e126 = (*limit_1);
        return _e126;
    }
    let _e127 = normal;
    let _e129 = (*light).center;
    let _e131 = (*p_2);
    let _e134 = denom;
    t_1 = (dot(_e127, (_e129.xyz - _e131)) / _e134);
    let _e136 = t_1;
    let _e139 = unnamed.originBias[3u];
    let _e142 = t_1;
    let _e143 = (*limit_1);
    if !(((_e136 > (_e139 * 0.004f)) && (_e142 < _e143))) {
        let _e147 = (*limit_1);
        return _e147;
    }
    let _e148 = (*p_2);
    let _e150 = (*light).center;
    let _e153 = t_1;
    let _e154 = (*d_1);
    q_1 = ((_e148 - _e150.xyz) + (_e154 * _e153));
    let _e157 = q_1;
    let _e158 = u_1;
    let _e161 = u_1;
    let _e162 = u_1;
    let _e164 = (abs(dot(_e157, _e158)) <= dot(_e161, _e162));
    phi_1616_ = _e164;
    if _e164 {
        let _e165 = q_1;
        let _e166 = v_4;
        let _e169 = v_4;
        let _e170 = v_4;
        phi_1616_ = (abs(dot(_e165, _e166)) <= dot(_e169, _e170));
    }
    let _e174 = phi_1616_;
    let _e175 = t_1;
    let _e176 = (*limit_1);
    return select(_e176, _e175, _e174);
}

fn panelCount_u0028_() -> u32 {
    let _e104 = unnamed.counts[3u];
    return min(_e104, 8u);
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e103 = (*x);
    return ((bitcast<u32>(_e103) & 2147483647u) == 2139095040u);
}

fn finite3_u0028_vf3_u003b(v_5: ptr<function, vec3<f32>>) -> bool {
    var param_20: vec3<f32>;
    var param_21: vec3<f32>;
    var phi_1634_: bool;

    let _e105 = (*v_5);
    param_20 = _e105;
    let _e106 = nanBits_u0028_vf3_u003b((&param_20));
    let _e108 = !(any(_e106));
    phi_1634_ = _e108;
    if _e108 {
        let _e109 = (*v_5);
        param_21 = _e109;
        let _e110 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_1634_ = !(any(_e110));
    }
    let _e114 = phi_1634_;
    return _e114;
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
    var phi_1648_: bool;
    var phi_1658_: bool;
    var phi_1665_: bool;
    var phi_1739_: bool;

    (*back) = false;
    let _e122 = (*p_3);
    param_22 = _e122;
    let _e123 = finite3_u0028_vf3_u003b((&param_22));
    let _e124 = !(_e123);
    phi_1648_ = _e124;
    if !(_e124) {
        let _e126 = (*d_2);
        param_23 = _e126;
        let _e127 = finite3_u0028_vf3_u003b((&param_23));
        phi_1648_ = !(_e127);
    }
    let _e130 = phi_1648_;
    phi_1658_ = _e130;
    if !(_e130) {
        let _e132 = (*limit_2);
        let _e133 = eps;
        phi_1658_ = !((_e132 > _e133));
    }
    let _e137 = phi_1658_;
    phi_1665_ = _e137;
    if !(_e137) {
        let _e139 = (*limit_2);
        param_24 = _e139;
        let _e140 = infiniteBits_u0028_f1_u003b((&param_24));
        phi_1665_ = _e140;
    }
    let _e142 = phi_1665_;
    if _e142 {
        let _e143 = (*limit_2);
        return _e143;
    }
    i_1 = 0u;
    loop {
        let _e144 = i_1;
        let _e145 = panelCount_u0028_();
        if (_e144 < _e145) {
            let _e147 = i_1;
            let _e150 = unnamed.panels[_e147];
            param_25.center = _e150.center;
            param_25.u = _e150.u;
            param_25.v = _e150.v;
            param_25.radiance = _e150.radiance;
            let _e159 = (*p_3);
            param_26 = _e159;
            let _e160 = (*d_2);
            param_27 = _e160;
            let _e161 = (*limit_2);
            param_28 = _e161;
            let _e162 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_25), (&param_26), (&param_27), (&param_28));
            (*limit_2) = _e162;
            continue;
        } else {
            break;
        }
        continuing {
            let _e163 = i_1;
            i_1 = (_e163 + bitcast<u32>(1i));
        }
    }
    let _e166 = (*limit_2);
    let _e167 = eps;
    if !((_e166 > _e167)) {
        let _e170 = (*limit_2);
        return _e170;
    }
    let _e171 = (*p_3);
    param_29 = _e171;
    let _e172 = (*d_2);
    param_30 = _e172;
    let _e173 = (*limit_2);
    param_31 = _e173;
    let _e174 = eps;
    param_32 = _e174;
    param_33 = false;
    let _e175 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_29), (&param_30), (&param_31), (&param_32), (&param_33), (&param_34));
    let _e176 = param_34;
    t_2 = _e176;
    id_1 = _e175;
    let _e177 = id_1;
    let _e178 = (_e177 >= 0i);
    phi_1739_ = _e178;
    if _e178 {
        let _e179 = sdfNormal;
        let _e180 = id_1;
        let _e185 = unnamed_1.scene[(2u * bitcast<u32>(_e180))];
        let _e188 = (*d_2);
        phi_1739_ = (dot((_e179 * _e185.xyz), _e188) > 0f);
    }
    let _e192 = phi_1739_;
    (*back) = _e192;
    let _e193 = t_2;
    return _e193;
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
    var phi_1771_: bool;

    let _e113 = (*offsetPos);
    let _e114 = (*point);
    delta = (_e113 - _e114);
    let _e116 = delta;
    let _e117 = (*normal_1);
    let _e119 = eps;
    if !((dot(_e116, _e117) > _e119)) {
        return false;
    }
    let _e122 = delta;
    distance_1 = length(_e122);
    let _e124 = distance_1;
    let _e125 = eps;
    let _e128 = !((_e124 > (2f * _e125)));
    phi_1771_ = _e128;
    if !(_e128) {
        let _e130 = distance_1;
        param_35 = _e130;
        let _e131 = infiniteBits_u0028_f1_u003b((&param_35));
        phi_1771_ = _e131;
    }
    let _e133 = phi_1771_;
    if _e133 {
        return false;
    }
    let _e134 = delta;
    let _e135 = distance_1;
    let _e138 = distance_1;
    let _e139 = eps;
    let _e141 = (*point);
    param_36 = _e141;
    param_37 = (_e134 / vec3(_e135));
    param_38 = (_e138 - _e139);
    let _e142 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_36), (&param_37), (&param_38), (&param_39));
    let _e143 = param_39;
    back_1 = _e143;
    let _e144 = distance_1;
    let _e145 = eps;
    return (_e142 >= (_e144 - _e145));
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
    var phi_2694_: bool;

    let _e111 = (*index_2);
    let _e113 = surface[_e111];
    w_1 = _e113;
    let _e114 = w_1;
    if (_e114 == 0u) {
        return;
    }
    let _e116 = w_1;
    let _e119 = unnamed_2.rows[_e116];
    pt = bitcast<vec3<f32>>(_e119.xyz);
    let _e122 = w_1;
    let _e126 = unnamed_2.rows[(_e122 + 1u)];
    normal_2 = bitcast<vec3<f32>>(_e126.xyz);
    let _e129 = (*index_2);
    let _e131 = seen[_e129];
    mask = _e131;
    k_1 = 1u;
    loop {
        let _e132 = k_1;
        if (_e132 < 5u) {
            let _e134 = k_1;
            let _e136 = quality[_e134];
            let _e138 = ((_e136 & 1u) != 0u);
            phi_2694_ = _e138;
            if _e138 {
                let _e139 = anchor;
                let _e140 = k_1;
                let _e142 = offsets[_e140];
                param_40 = (_e139 + _e142);
                let _e144 = pt;
                param_41 = _e144;
                let _e145 = normal_2;
                param_42 = _e145;
                let _e146 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_40), (&param_41), (&param_42));
                phi_2694_ = _e146;
            }
            let _e148 = phi_2694_;
            if _e148 {
                let _e149 = k_1;
                let _e152 = mask;
                mask = (_e152 | (1u << bitcast<u32>(_e149)));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e154 = k_1;
            k_1 = (_e154 + bitcast<u32>(1i));
        }
    }
    let _e157 = (*index_2);
    let _e158 = mask;
    seen[_e157] = _e158;
    return;
}

fn duplicate_u0028_u1_u003b(k_2: ptr<function, u32>) -> bool {
    var j_2: u32;

    j_2 = 0u;
    loop {
        let _e104 = j_2;
        let _e105 = (*k_2);
        if (_e104 < _e105) {
            let _e107 = (*k_2);
            let _e109 = offsets[_e107];
            let _e110 = j_2;
            let _e112 = offsets[_e110];
            if all((_e109 == _e112)) {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e115 = j_2;
            j_2 = (_e115 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn boundOffset_u0028_vf3_u003b(v_6: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e103 = (*v_6);
    let _e104 = (*v_6);
    let _e105 = spacing;
    return (_e103 * min(1f, (0.44999f / max(length((_e104 / _e105)), 0.000000000001f))));
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e104 = gl_LocalInvocationIndex_1;
    if (_e104 == 0u) {
        let _e106 = (*value);
        ddgiDecision = _e106;
    }
    let _e107 = workgroupUniformLoad(&ddgiDecision); result = _e107;
    let _e108 = result;
    return _e108;
}

fn findTargets_u0028_() {
    var best_2: f32;
    var second: f32;
    var c_2: u32;
    var i_2: u32;
    var index_3: u32;
    var w_2: u32;
    var area: f32;
    var phi_2608_: bool;

    let _e110 = quality[0i];
    choose = select(0u, 1u, (_e110 != 3u));
    target_[1i] = 0u;
    target_[0i] = 0u;
    best_2 = 0f;
    second = 0f;
    c_2 = 0u;
    loop {
        let _e115 = c_2;
        if (_e115 < 8u) {
            i_2 = 0u;
            loop {
                let _e117 = i_2;
                let _e118 = c_2;
                let _e121 = ranges[_e118][1u];
                if (_e117 < _e121) {
                    let _e123 = c_2;
                    let _e125 = i_2;
                    index_3 = ((48u * _e123) + _e125);
                    let _e127 = index_3;
                    let _e129 = surface[_e127];
                    w_2 = _e129;
                    let _e130 = w_2;
                    let _e131 = (_e130 == 0u);
                    phi_2608_ = _e131;
                    if !(_e131) {
                        let _e133 = index_3;
                        let _e135 = seen[_e133];
                        phi_2608_ = (_e135 != 0u);
                    }
                    let _e138 = phi_2608_;
                    if _e138 {
                        continue;
                    }
                    choose = 1u;
                    let _e139 = w_2;
                    let _e143 = unnamed_2.rows[_e139][3u];
                    area = bitcast<f32>(_e143);
                    let _e145 = area;
                    let _e146 = best_2;
                    if (_e145 > _e146) {
                        let _e149 = target_[0i];
                        target_[1i] = _e149;
                        let _e151 = best_2;
                        second = _e151;
                        let _e152 = w_2;
                        target_[0i] = _e152;
                        let _e154 = area;
                        best_2 = _e154;
                    } else {
                        let _e155 = area;
                        let _e156 = second;
                        if (_e155 > _e156) {
                            let _e158 = w_2;
                            target_[1i] = _e158;
                            let _e160 = area;
                            second = _e160;
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e161 = i_2;
                    i_2 = (_e161 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e164 = c_2;
            c_2 = (_e164 + bitcast<u32>(1i));
        }
    }
    return;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e103 = unnamed.counts;
    return clamp(_e103.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_5: vec4<u32>;

    let _e104 = (*level);
    if (_e104 == 0u) {
        let _e107 = unnamed.nearRing;
        local_5 = _e107;
    } else {
        let _e109 = unnamed.farRing;
        local_5 = _e109;
    }
    let _e110 = local_5;
    let _e112 = gridSize_u0028_();
    return (_e110.xyz % _e112);
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_6: vec4<f32>;

    let _e104 = (*level_1);
    if (_e104 == 0u) {
        let _e107 = unnamed.stepLimit;
        local_6 = _e107;
    } else {
        let _e109 = unnamed.farStepLimit;
        local_6 = _e109;
    }
    let _e110 = local_6;
    return _e110;
}

fn levelOrigin_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_7: vec4<f32>;

    let _e104 = (*level_2);
    if (_e104 == 0u) {
        let _e107 = unnamed.originBias;
        local_7 = _e107;
    } else {
        let _e109 = unnamed.farOriginBias;
        local_7 = _e109;
    }
    let _e110 = local_7;
    return _e110;
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e103 = gridSize_u0028_();
    s_1 = _e103;
    let _e105 = s_1[0u];
    let _e107 = s_1[1u];
    let _e110 = s_1[2u];
    return ((_e105 * _e107) * _e110);
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_3: u32;
    var s_2: vec3<u32>;
    var p_4: vec3<u32>;
    var param_43: u32;
    var param_44: u32;
    var param_45: u32;

    let _e109 = (*slot_1);
    let _e110 = levelSize_u0028_();
    level_3 = (_e109 / _e110);
    let _e112 = gridSize_u0028_();
    s_2 = _e112;
    let _e113 = (*slot_1);
    let _e115 = s_2[0u];
    let _e117 = (*slot_1);
    let _e119 = s_2[0u];
    let _e122 = s_2[1u];
    let _e124 = (*slot_1);
    let _e126 = s_2[0u];
    let _e128 = s_2[1u];
    let _e132 = s_2[2u];
    p_4 = vec3<u32>((_e113 % _e115), ((_e117 / _e119) % _e122), ((_e124 / (_e126 * _e128)) % _e132));
    let _e135 = level_3;
    param_43 = _e135;
    let _e136 = levelOrigin_u0028_u1_u003b((&param_43));
    let _e138 = level_3;
    param_44 = _e138;
    let _e139 = levelStep_u0028_u1_u003b((&param_44));
    let _e141 = p_4;
    let _e142 = s_2;
    let _e144 = level_3;
    param_45 = _e144;
    let _e145 = ring_u0028_u1_u003b((&param_45));
    let _e147 = s_2;
    return (_e136.xyz + (_e139.xyz * vec3<f32>((((_e141 + _e142) - _e145) % _e147))));
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_3: vec3<u32>;
    var p_5: vec3<u32>;
    var param_46: u32;

    let _e107 = gridSize_u0028_();
    s_3 = _e107;
    let _e110 = unnamed.frame[3u];
    if (_e110 == 0u) {
        let _e113 = (*logical)[0u];
        let _e115 = s_3[0u];
        let _e117 = (*logical)[1u];
        let _e119 = s_3[1u];
        let _e121 = (*logical)[2u];
        return (_e113 + (_e115 * (_e117 + (_e119 * _e121))));
    }
    let _e126 = (*logical);
    let _e127 = (*level_4);
    param_46 = _e127;
    let _e128 = ring_u0028_u1_u003b((&param_46));
    let _e130 = s_3;
    p_5 = ((_e126 + _e128) % _e130);
    let _e132 = (*level_4);
    let _e133 = levelSize_u0028_();
    let _e136 = p_5[0u];
    let _e139 = s_3[0u];
    let _e141 = p_5[1u];
    let _e143 = s_3[1u];
    let _e145 = p_5[2u];
    return (((_e132 * _e133) + _e136) + (_e139 * (_e141 + (_e143 * _e145))));
}

fn corner_u0028_u1_u003b(i_3: ptr<function, u32>) -> vec3<i32> {
    let _e103 = (*i_3);
    let _e106 = (*i_3);
    let _e111 = (*i_3);
    return vec3<i32>(bitcast<i32>((_e103 & 1u)), bitcast<i32>(((_e106 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e111 >> bitcast<u32>(2u))));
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
    var phi_2529_: bool;
    var phi_2554_: bool;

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
    let _e160 = (*logical_1);
    let _e161 = c_3;
    param_47 = _e161;
    let _e162 = corner_u0028_u1_u003b((&param_47));
    base = (_e160 - _e162);
    let _e166 = unnamed.frame[0u];
    if (_e166 != 0u) {
        j_3 = 0u;
        loop {
            let _e168 = j_3;
            if (_e168 < 8u) {
                let _e170 = j_3;
                let _e171 = c_3;
                if (_e170 == _e171) {
                    continue;
                }
                let _e173 = base;
                let _e174 = j_3;
                param_48 = _e174;
                let _e175 = corner_u0028_u1_u003b((&param_48));
                param_49 = bitcast<vec3<u32>>((_e173 + _e175));
                let _e178 = (*level_5);
                param_50 = _e178;
                let _e179 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_49), (&param_50));
                other = _e179;
                let _e180 = other;
                let _e181 = (*slots);
                if (_e180 >= _e181) {
                    continue;
                }
                let _e183 = other;
                let _e188 = unnamed_3.atlas[((_e183 * 321u) + 320u)];
                meta_ = _e188;
                let _e190 = meta_[3u];
                let _e191 = (_e190 > 0f);
                phi_2529_ = _e191;
                if _e191 {
                    let _e192 = other;
                    param_51 = _e192;
                    let _e193 = gridPosition_u0028_u1_u003b((&param_51));
                    let _e194 = meta_;
                    param_52 = (_e193 + _e194.xyz);
                    let _e197 = pt_1;
                    param_53 = _e197;
                    let _e198 = normal_3;
                    param_54 = _e198;
                    let _e199 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_52), (&param_53), (&param_54));
                    phi_2529_ = _e199;
                }
                let _e201 = phi_2529_;
                if _e201 {
                    return;
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e202 = j_3;
                j_3 = (_e202 + bitcast<u32>(1i));
            }
        }
    }
    let _e205 = (*index_4);
    let _e206 = w_3;
    surface[_e205] = _e206;
    let _e209 = quality[0i];
    let _e211 = ((_e209 & 1u) != 0u);
    phi_2554_ = _e211;
    if _e211 {
        let _e212 = anchor;
        let _e214 = offsets[0i];
        param_55 = (_e212 + _e214);
        let _e216 = pt_1;
        param_56 = _e216;
        let _e217 = normal_3;
        param_57 = _e217;
        let _e218 = covers_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_55), (&param_56), (&param_57));
        phi_2554_ = _e218;
    }
    let _e220 = phi_2554_;
    if _e220 {
        let _e221 = (*index_4);
        seen[_e221] = 1u;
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
    var phi_1902_: bool;
    var phi_1903_: bool;
    var phi_1973_: bool;

    backs = 0u;
    nearBack = 1000000000000000000000000000000f;
    nearFront = 1000000000000000000000000000000f;
    farFront = 0f;
    backDir = vec3<f32>(0f, 0f, 0f);
    frontDir = vec3<f32>(0f, 0f, 0f);
    farDir = vec3<f32>(0f, 0f, 0f);
    let _e128 = traceLimit;
    limit_3 = _e128;
    nearby = false;
    i_5 = 0u;
    loop {
        let _e129 = i_5;
        if (_e129 < 32u) {
            let _e131 = (*start_1);
            let _e132 = i_5;
            let _e135 = observations[(_e131 + _e132)];
            hit = _e135;
            let _e136 = hit;
            d_3 = _e136.xyz;
            let _e139 = hit[3u];
            t_3 = abs(_e139);
            let _e142 = hit[3u];
            back_2 = (_e142 < 0f);
            let _e144 = back_2;
            if _e144 {
                let _e145 = backs;
                backs = (_e145 + bitcast<u32>(1i));
                let _e148 = t_3;
                let _e149 = nearBack;
                if (_e148 < _e149) {
                    let _e151 = t_3;
                    nearBack = _e151;
                    let _e152 = d_3;
                    backDir = _e152;
                }
            } else {
                let _e153 = nearby;
                phi_1903_ = _e153;
                if !(_e153) {
                    let _e155 = t_3;
                    let _e156 = limit_3;
                    let _e157 = (_e155 < _e156);
                    phi_1902_ = _e157;
                    if _e157 {
                        let _e158 = d_3;
                        let _e160 = t_3;
                        let _e162 = spacing;
                        phi_1902_ = all(((abs(_e158) * _e160) <= _e162));
                    }
                    let _e166 = phi_1902_;
                    phi_1903_ = _e166;
                }
                let _e168 = phi_1903_;
                nearby = _e168;
                let _e169 = t_3;
                let _e170 = nearFront;
                if (_e169 < _e170) {
                    let _e172 = t_3;
                    nearFront = _e172;
                    let _e173 = d_3;
                    frontDir = _e173;
                } else {
                    let _e174 = t_3;
                    let _e175 = farFront;
                    if (_e174 > _e175) {
                        let _e177 = t_3;
                        farFront = _e177;
                        let _e178 = d_3;
                        farDir = _e178;
                    }
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e179 = i_5;
            i_5 = (_e179 + bitcast<u32>(1i));
        }
    }
    let _e182 = nearFront;
    let _e183 = (*inset);
    if (_e182 < _e183) {
        let _e185 = frontDir;
        let _e187 = (*inset);
        let _e189 = (*p_6);
        param_58 = _e189;
        param_59 = -(_e185);
        param_60 = (2f * _e187);
        let _e190 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_58), (&param_59), (&param_60), (&param_61));
        let _e191 = param_61;
        unused = _e191;
        opposite = _e190;
        let _e192 = (*inset);
        let _e193 = nearFront;
        let _e194 = opposite;
        (*inset) = min(_e192, (0.5f * (_e193 + _e194)));
    }
    let _e198 = backs;
    inside_1 = (_e198 >= 8u);
    let _e200 = inside_1;
    if _e200 {
        let _e201 = backDir;
        let _e202 = nearBack;
        let _e203 = (*inset);
        local_8 = (_e201 * (_e202 + (0.5f * _e203)));
    } else {
        local_8 = vec3<f32>(0f, 0f, 0f);
    }
    let _e207 = local_8;
    escape = _e207;
    let _e208 = inside_1;
    let _e210 = nearFront;
    let _e211 = (*inset);
    let _e213 = (!(_e208) && (_e210 < _e211));
    phi_1973_ = _e213;
    if _e213 {
        let _e214 = frontDir;
        let _e215 = farDir;
        phi_1973_ = (dot(_e214, _e215) <= 0f);
    }
    let _e219 = phi_1973_;
    if _e219 {
        let _e220 = farDir;
        escape = _e220;
    }
    let _e221 = inside_1;
    let _e223 = nearby;
    let _e225 = nearFront;
    let _e226 = (*inset);
    let _e228 = escape;
    return Clearance((!(_e221) && _e223), (_e225 >= _e226), _e228);
}

fn assess_u0028_u1_u003b_u1_u003b_f1_u003b(k_3: ptr<function, u32>, start_2: ptr<function, u32>, inset_1: ptr<function, f32>) -> vec3<f32> {
    var test: Clearance;
    var param_62: vec3<f32>;
    var param_63: f32;
    var param_64: u32;

    let _e109 = anchor;
    let _e110 = (*k_3);
    let _e112 = offsets[_e110];
    param_62 = (_e109 + _e112);
    let _e114 = (*inset_1);
    param_63 = _e114;
    let _e115 = (*start_2);
    param_64 = _e115;
    let _e116 = inspect_u0028_vf3_u003b_f1_u003b_u1_u003b((&param_62), (&param_63), (&param_64));
    test = _e116;
    let _e117 = (*k_3);
    let _e119 = test.valid;
    let _e122 = test.clear;
    quality[_e117] = (select(0u, 1u, _e119) | (select(0u, 1u, _e122) << bitcast<u32>(1u)));
    let _e129 = test.escape;
    return _e129;
}

fn placementDirection_u0028_u1_u003b(i_6: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var a_2: f32;

    let _e105 = (*i_6);
    z = (1f - (((2f * f32(_e105)) + 1f) / 32f));
    let _e111 = (*i_6);
    a_2 = (6.2831855f * fract((f32(_e111) * 0.618034f)));
    let _e116 = z;
    let _e117 = z;
    let _e121 = a_2;
    let _e123 = a_2;
    let _e126 = (vec2<f32>(cos(_e121), sin(_e123)) * sqrt((1f - (_e116 * _e117))));
    let _e127 = z;
    return vec3<f32>(_e126.x, _e126.y, _e127);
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

    let _e113 = (*i_7);
    param_65 = _e113;
    let _e114 = placementDirection_u0028_u1_u003b((&param_65));
    d_4 = _e114;
    let _e115 = anchor;
    let _e116 = (*offset);
    param_66 = (_e115 + _e116);
    let _e118 = d_4;
    param_67 = _e118;
    let _e119 = traceLimit;
    param_68 = _e119;
    let _e120 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_66), (&param_67), (&param_68), (&param_69));
    let _e121 = param_69;
    back_3 = _e121;
    t_4 = _e120;
    let _e122 = d_4;
    let _e123 = back_3;
    if _e123 {
        let _e124 = t_4;
        local_9 = -(_e124);
    } else {
        let _e126 = t_4;
        local_9 = _e126;
    }
    let _e127 = local_9;
    return vec4<f32>(_e122.x, _e122.y, _e122.z, _e127);
}

fn before_u0028_vi3_u003b_vi3_u003b(a_3: ptr<function, vec3<i32>>, b_1: ptr<function, vec3<i32>>) -> bool {
    var local_10: bool;
    var local_11: bool;

    let _e107 = (*a_3)[0u];
    let _e109 = (*b_1)[0u];
    if (_e107 != _e109) {
        let _e112 = (*a_3)[0u];
        let _e114 = (*b_1)[0u];
        local_10 = (_e112 < _e114);
    } else {
        let _e117 = (*a_3)[1u];
        let _e119 = (*b_1)[1u];
        if (_e117 != _e119) {
            let _e122 = (*a_3)[1u];
            let _e124 = (*b_1)[1u];
            local_11 = (_e122 < _e124);
        } else {
            let _e127 = (*a_3)[2u];
            let _e129 = (*b_1)[2u];
            local_11 = (_e127 < _e129);
        }
        let _e131 = local_11;
        local_10 = _e131;
    }
    let _e132 = local_10;
    return _e132;
}

fn proposal_u0028_u1_u003b(slot_2: ptr<function, u32>) -> u32 {
    let _e103 = (*slot_2);
    return (28u + (2u * _e103));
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
    var phi_2059_: bool;
    var phi_2116_: bool;

    let _e116 = (*level_6);
    let _e120 = unnamed_2.rows[_e116][3u];
    first_1 = _e120;
    let _e121 = (*level_6);
    let _e125 = unnamed_2.rows[2i][_e121];
    count = _e125;
    cap = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows))));
    let _e130 = first_1;
    let _e131 = (*slots_1);
    param_70 = _e131;
    let _e132 = proposal_u0028_u1_u003b((&param_70));
    let _e134 = first_1;
    let _e135 = cap;
    let _e137 = ((_e130 < _e132) || (_e134 >= _e135));
    phi_2059_ = _e137;
    if !(_e137) {
        let _e139 = count;
        let _e140 = cap;
        let _e141 = first_1;
        phi_2059_ = (_e139 >= (_e140 - _e141));
    }
    let _e145 = phi_2059_;
    if _e145 {
        return vec2<u32>(0u, 0u);
    }
    lo_1 = 0u;
    let _e146 = count;
    hi_1 = _e146;
    loop {
        let _e147 = lo_1;
        let _e148 = hi_1;
        if (_e147 < _e148) {
            let _e150 = lo_1;
            let _e151 = hi_1;
            let _e152 = lo_1;
            mid = (_e150 + ((_e151 - _e152) / 2u));
            let _e156 = first_1;
            let _e157 = mid;
            let _e161 = unnamed_2.rows[(_e156 + _e157)];
            param_71 = bitcast<vec3<i32>>(_e161.xyz);
            let _e164 = (*cell_1);
            param_72 = _e164;
            let _e165 = before_u0028_vi3_u003b_vi3_u003b((&param_71), (&param_72));
            if _e165 {
                let _e166 = mid;
                lo_1 = (_e166 + 1u);
            } else {
                let _e168 = mid;
                hi_1 = _e168;
            }
            continue;
        } else {
            break;
        }
    }
    let _e169 = lo_1;
    let _e170 = count;
    let _e171 = (_e169 == _e170);
    phi_2116_ = _e171;
    if !(_e171) {
        let _e173 = first_1;
        let _e174 = lo_1;
        let _e178 = unnamed_2.rows[(_e173 + _e174)];
        let _e181 = (*cell_1);
        phi_2116_ = any((bitcast<vec3<i32>>(_e178.xyz) != _e181));
    }
    let _e185 = phi_2116_;
    if _e185 {
        return vec2<u32>(0u, 0u);
    }
    let _e186 = first_1;
    let _e187 = lo_1;
    let _e192 = unnamed_2.rows[(_e186 + _e187)][3u];
    start_3 = _e192;
    let _e193 = first_1;
    let _e194 = lo_1;
    let _e200 = unnamed_2.rows[((_e193 + _e194) + 1u)][3u];
    end_1 = _e200;
    let _e201 = start_3;
    let _e202 = first_1;
    let _e203 = count;
    let _e206 = end_1;
    let _e207 = cap;
    let _e210 = end_1;
    let _e211 = start_3;
    if (((_e201 <= (_e202 + _e203)) || (_e206 > _e207)) || (_e210 < _e211)) {
        return vec2<u32>(0u, 0u);
    }
    let _e214 = start_3;
    let _e215 = end_1;
    let _e216 = start_3;
    return vec2<u32>(_e214, min(((_e215 - _e216) / 2u), 48u));
}

fn inGrid_u0028_vi3_u003b(p_7: ptr<function, vec3<i32>>) -> bool {
    var phi_553_: bool;

    let _e103 = (*p_7);
    let _e105 = all((_e103 >= vec3<i32>(0i, 0i, 0i)));
    phi_553_ = _e105;
    if _e105 {
        let _e106 = (*p_7);
        let _e107 = gridSize_u0028_();
        phi_553_ = all((_e106 < bitcast<vec3<i32>>(_e107)));
    }
    let _e112 = phi_553_;
    return _e112;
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
    var phi_2887_: bool;

    let _e155 = (*probe);
    param_73 = _e155;
    let _e156 = proposal_u0028_u1_u003b((&param_73));
    at_1 = _e156;
    let _e157 = gl_LocalInvocationIndex_1;
    lane = _e157;
    let _e158 = lane;
    if (_e158 == 0u) {
        atomicStore((&incomplete), 0u);
        let _e160 = (*old);
        offsets[0i] = _e160;
        offsets[1i] = vec3<f32>(0f, 0f, 0f);
    }
    let _e163 = lane;
    if (_e163 < 8u) {
        let _e165 = (*logical_2);
        let _e166 = lane;
        param_74 = _e166;
        let _e167 = corner_u0028_u1_u003b((&param_74));
        base_1 = (_e165 - _e167);
        let _e169 = lane;
        let _e170 = base_1;
        param_75 = _e170;
        let _e171 = inGrid_u0028_vi3_u003b((&param_75));
        phi_2887_ = _e171;
        if _e171 {
            let _e172 = base_1;
            param_76 = (_e172 + vec3<i32>(1i, 1i, 1i));
            let _e174 = inGrid_u0028_vi3_u003b((&param_76));
            phi_2887_ = _e174;
        }
        let _e176 = phi_2887_;
        if _e176 {
            let _e177 = (*absolute);
            let _e178 = lane;
            param_77 = _e178;
            let _e179 = corner_u0028_u1_u003b((&param_77));
            let _e181 = (*level_7);
            param_78 = _e181;
            param_79 = (_e177 - _e179);
            let _e182 = (*slots_2);
            param_80 = _e182;
            let _e183 = witnesses_u0028_u1_u003b_vi3_u003b_u1_u003b((&param_78), (&param_79), (&param_80));
            local_12 = _e183;
        } else {
            local_12 = vec2<u32>(0u, 0u);
        }
        let _e184 = local_12;
        ranges[_e169] = _e184;
    }
    let _e186 = lane;
    if (_e186 < 32u) {
        let _e188 = lane;
        let _e189 = (*old);
        param_81 = _e189;
        let _e190 = lane;
        param_82 = _e190;
        let _e191 = observe_u0028_vf3_u003b_u1_u003b((&param_81), (&param_82));
        observations[_e188] = _e191;
    }
    workgroupBarrier();
    let _e193 = lane;
    if (_e193 == 0u) {
        let _e195 = (*old);
        param_83 = 0u;
        param_84 = 0u;
        let _e196 = (*inset_2);
        param_85 = _e196;
        let _e197 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_83), (&param_84), (&param_85));
        escape_1 = (_e195 + _e197);
        let _e199 = escape_1;
        let _e200 = spacing;
        let _e204 = (*old);
        let _e205 = escape_1;
        offsets[2i] = select(_e205, _e204, vec3((length((_e199 / _e200)) >= 0.45f)));
    }
    workgroupBarrier();
    let _e209 = lane;
    i_8 = _e209;
    loop {
        let _e210 = i_8;
        if (_e210 < 384u) {
            let _e212 = i_8;
            param_86 = _e212;
            let _e213 = (*level_7);
            param_87 = _e213;
            let _e214 = (*logical_2);
            param_88 = _e214;
            let _e215 = (*slots_2);
            param_89 = _e215;
            findRequired_u0028_u1_u003b_u1_u003b_vi3_u003b_u1_u003b((&param_86), (&param_87), (&param_88), (&param_89));
            continue;
        } else {
            break;
        }
        continuing {
            let _e216 = i_8;
            i_8 = (_e216 + 128u);
        }
    }
    workgroupBarrier();
    let _e218 = lane;
    if (_e218 == 0u) {
        findTargets_u0028_();
    }
    workgroupBarrier();
    let _e220 = choose;
    param_90 = _e220;
    let _e221 = ddgiUniform_u0028_u1_u003b((&param_90));
    if (_e221 != 0u) {
        let _e223 = lane;
        if (_e223 < 2u) {
            let _e225 = lane;
            let _e227 = target_[_e225];
            w_4 = _e227;
            let _e228 = (*old);
            offset_1 = _e228;
            let _e229 = w_4;
            if (_e229 != 0u) {
                let _e231 = w_4;
                let _e234 = unnamed_2.rows[_e231];
                pt_2 = bitcast<vec3<f32>>(_e234.xyz);
                let _e237 = w_4;
                let _e241 = unnamed_2.rows[(_e237 + 1u)];
                n = bitcast<vec3<f32>>(_e241.xyz);
                let _e244 = (*inset_2);
                let _e246 = pt_2;
                param_91 = _e246;
                let _e247 = n;
                param_92 = _e247;
                param_93 = (2f * _e244);
                let _e248 = tracePlacement_u0028_vf3_u003b_vf3_u003b_f1_u003b_b1_u003b((&param_91), (&param_92), (&param_93), (&param_94));
                let _e249 = param_94;
                back_4 = _e249;
                gap = (_e248 * 0.5f);
                let _e251 = pt_2;
                let _e252 = n;
                let _e253 = gap;
                let _e256 = anchor;
                param_95 = ((_e251 + (_e252 * _e253)) - _e256);
                let _e258 = boundOffset_u0028_vf3_u003b((&param_95));
                offset_1 = _e258;
            }
            let _e259 = lane;
            let _e261 = offset_1;
            offsets[(3u + _e259)] = _e261;
        }
        workgroupBarrier();
        let _e263 = lane;
        k_4 = (1u + (_e263 / 32u));
        let _e266 = k_4;
        param_96 = _e266;
        let _e267 = duplicate_u0028_u1_u003b((&param_96));
        test_1 = !(_e267);
        let _e269 = test_1;
        if _e269 {
            let _e270 = lane;
            let _e271 = k_4;
            let _e272 = lane;
            let _e275 = offsets[_e271];
            param_97 = _e275;
            param_98 = (_e272 % 32u);
            let _e276 = observe_u0028_vf3_u003b_u1_u003b((&param_97), (&param_98));
            observations[_e270] = _e276;
        }
        workgroupBarrier();
        let _e278 = lane;
        if ((_e278 % 32u) == 0u) {
            let _e281 = test_1;
            if _e281 {
                let _e282 = k_4;
                param_99 = _e282;
                let _e283 = lane;
                param_100 = _e283;
                let _e284 = (*inset_2);
                param_101 = _e284;
                let _e285 = assess_u0028_u1_u003b_u1_u003b_f1_u003b((&param_99), (&param_100), (&param_101));
            } else {
                let _e286 = k_4;
                quality[_e286] = 0u;
            }
        }
        workgroupBarrier();
        let _e288 = lane;
        i_9 = _e288;
        loop {
            let _e289 = i_9;
            if (_e289 < 384u) {
                let _e291 = i_9;
                param_102 = _e291;
                score_u0028_u1_u003b((&param_102));
                continue;
            } else {
                break;
            }
            continuing {
                let _e292 = i_9;
                i_9 = (_e292 + 128u);
            }
        }
    }
    let _e294 = sdfUnknown;
    if _e294 {
        let _e295 = atomicOr((&incomplete), 1u);
    }
    workgroupBarrier();
    let _e296 = lane;
    if (_e296 == 0u) {
        let _e298 = atomicLoad((&incomplete));
        if (_e298 != 0u) {
            let _e300 = at_1;
            unnamed_2.rows[_e300][3u] = 0u;
            let _e304 = at_1;
            unnamed_2.rows[(_e304 + 1u)][0u] = 1u;
        } else {
            let _e309 = choose;
            if (_e309 != 0u) {
                let _e311 = at_1;
                param_103 = _e311;
                commitBest_u0028_u1_u003b((&param_103));
            }
        }
    }
    return;
}

fn touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, v_7: ptr<function, vec3<f32>>) -> bool {
    let _e105 = anchor;
    let _e106 = (*center);
    let _e109 = (*u_2);
    let _e111 = (*v_7);
    let _e114 = spacing;
    return all((abs((_e105 - _e106)) <= ((abs(_e109) + abs(_e111)) + (_e114 * 2f))));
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
    var phi_2242_: bool;
    var phi_2251_: bool;
    var phi_2260_: bool;
    var phi_2276_: bool;
    var phi_2298_: bool;
    var phi_2299_: bool;

    let _e118 = unnamed_2.rows[3i][0u];
    oldCount = min(_e118, 8u);
    i_10 = 0u;
    loop {
        let _e120 = i_10;
        let _e121 = panelCount_u0028_();
        let _e122 = oldCount;
        if (_e120 < max(_e121, _e122)) {
            let _e125 = i_10;
            at_2 = (4u + (3u * _e125));
            let _e128 = i_10;
            let _e131 = unnamed.panels[_e128];
            p_8.center = _e131.center;
            p_8.u = _e131.u;
            p_8.v = _e131.v;
            p_8.radiance = _e131.radiance;
            let _e140 = at_2;
            let _e143 = unnamed_2.rows[_e140];
            c_4 = bitcast<vec3<f32>>(_e143.xyz);
            let _e146 = at_2;
            let _e150 = unnamed_2.rows[(_e146 + 1u)];
            u_3 = bitcast<vec3<f32>>(_e150.xyz);
            let _e153 = at_2;
            let _e157 = unnamed_2.rows[(_e153 + 2u)];
            v_8 = bitcast<vec3<f32>>(_e157.xyz);
            let _e160 = i_10;
            let _e161 = panelCount_u0028_();
            let _e163 = i_10;
            let _e164 = oldCount;
            let _e166 = ((_e160 < _e161) && (_e163 < _e164));
            phi_2242_ = _e166;
            if _e166 {
                let _e168 = p_8.center;
                let _e170 = c_4;
                phi_2242_ = all((_e168.xyz == _e170));
            }
            let _e174 = phi_2242_;
            phi_2251_ = _e174;
            if _e174 {
                let _e176 = p_8.u;
                let _e178 = u_3;
                phi_2251_ = all((_e176.xyz == _e178));
            }
            let _e182 = phi_2251_;
            phi_2260_ = _e182;
            if _e182 {
                let _e184 = p_8.v;
                let _e186 = v_8;
                phi_2260_ = all((_e184.xyz == _e186));
            }
            let _e190 = phi_2260_;
            if _e190 {
                continue;
            }
            let _e191 = i_10;
            let _e192 = oldCount;
            let _e193 = (_e191 < _e192);
            phi_2276_ = _e193;
            if _e193 {
                let _e194 = c_4;
                param_104 = _e194;
                let _e195 = u_3;
                param_105 = _e195;
                let _e196 = v_8;
                param_106 = _e196;
                let _e197 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_104), (&param_105), (&param_106));
                phi_2276_ = _e197;
            }
            let _e199 = phi_2276_;
            phi_2299_ = _e199;
            if !(_e199) {
                let _e201 = i_10;
                let _e202 = panelCount_u0028_();
                let _e203 = (_e201 < _e202);
                phi_2298_ = _e203;
                if _e203 {
                    let _e205 = p_8.center;
                    param_107 = _e205.xyz;
                    let _e208 = p_8.u;
                    param_108 = _e208.xyz;
                    let _e211 = p_8.v;
                    param_109 = _e211.xyz;
                    let _e213 = touches_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_107), (&param_108), (&param_109));
                    phi_2298_ = _e213;
                }
                let _e215 = phi_2298_;
                phi_2299_ = _e215;
            }
            let _e217 = phi_2299_;
            if _e217 {
                return true;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e218 = i_10;
            i_10 = (_e218 + bitcast<u32>(1i));
        }
    }
    return false;
}

fn nanBits_u0028_vf4_u003b(v_9: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e103 = (*v_9);
    return ((bitcast<vec4<u32>>(_e103) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_10: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e103 = (*v_10);
    return ((bitcast<vec4<u32>>(_e103) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_110: vec4<f32>;
    var param_111: vec4<f32>;
    var param_112: vec4<f32>;
    var phi_485_: bool;
    var phi_492_: bool;
    var phi_501_: bool;
    var phi_510_: bool;
    var phi_520_: bool;

    let _e106 = unnamed.stepLimit;
    let _e108 = all((_e106 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_485_ = _e108;
    if _e108 {
        let _e110 = unnamed.stepLimit;
        param_110 = _e110;
        let _e111 = infiniteBits_u0028_vf4_u003b((&param_110));
        phi_485_ = !(any(_e111));
    }
    let _e115 = phi_485_;
    phi_492_ = _e115;
    if _e115 {
        let _e118 = unnamed.originBias[3u];
        phi_492_ = (_e118 > 0f);
    }
    let _e121 = phi_492_;
    phi_501_ = _e121;
    if _e121 {
        let _e123 = unnamed.originBias;
        param_111 = _e123;
        let _e124 = nanBits_u0028_vf4_u003b((&param_111));
        phi_501_ = !(any(_e124));
    }
    let _e128 = phi_501_;
    phi_510_ = _e128;
    if _e128 {
        let _e130 = unnamed.originBias;
        param_112 = _e130;
        let _e131 = infiniteBits_u0028_vf4_u003b((&param_112));
        phi_510_ = !(any(_e131));
    }
    let _e135 = phi_510_;
    phi_520_ = _e135;
    if _e135 {
        let _e138 = unnamed.stepLimit[3u];
        let _e141 = unnamed.originBias[3u];
        phi_520_ = (_e138 > (_e141 * 0.004f));
    }
    let _e145 = phi_520_;
    return _e145;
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
    var phi_3117_: bool;
    var phi_3138_: bool;
    var phi_3150_: bool;
    var phi_3151_: bool;
    var phi_3182_: bool;
    var phi_3189_: bool;
    var phi_3196_: bool;
    var phi_3203_: bool;
    var phi_3236_: bool;
    var phi_3314_: bool;
    var phi_3319_: bool;
    var phi_3340_: bool;
    var phi_3370_: bool;
    var phi_3392_: bool;

    let _e128 = (*probe_1);
    let _e129 = (*slots_3);
    let _e130 = (_e128 >= _e129);
    phi_3117_ = _e130;
    if !(_e130) {
        let _e132 = (*slots_3);
        param_113 = _e132;
        let _e133 = proposal_u0028_u1_u003b((&param_113));
        phi_3117_ = (_e133 > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.rows)))));
    }
    let _e140 = phi_3117_;
    if _e140 {
        return;
    }
    let _e141 = (*probe_1);
    param_114 = _e141;
    let _e142 = proposal_u0028_u1_u003b((&param_114));
    at_3 = _e142;
    let _e143 = (*probe_1);
    let _e144 = levelSize_u0028_();
    level_8 = (_e143 / _e144);
    let _e146 = at_3;
    unnamed_2.rows[_e146][3u] = 0u;
    let _e150 = level_8;
    let _e151 = (_e150 > 1u);
    phi_3138_ = _e151;
    if !(_e151) {
        let _e153 = validGrid_u0028_();
        phi_3138_ = !(_e153);
    }
    let _e156 = phi_3138_;
    phi_3151_ = _e156;
    if !(_e156) {
        let _e160 = unnamed.frame[3u];
        let _e161 = (_e160 != 0u);
        phi_3150_ = _e161;
        if _e161 {
            let _e164 = unnamed.frame[1u];
            phi_3150_ = (_e164 == 0u);
        }
        let _e167 = phi_3150_;
        phi_3151_ = _e167;
    }
    let _e169 = phi_3151_;
    if _e169 {
        return;
    }
    let _e170 = level_8;
    param_115 = _e170;
    let _e171 = levelStep_u0028_u1_u003b((&param_115));
    grid_1 = _e171;
    let _e172 = grid_1;
    spacing = _e172.xyz;
    let _e175 = grid_1[3u];
    traceLimit = _e175;
    let _e176 = (*probe_1);
    param_116 = _e176;
    let _e177 = gridPosition_u0028_u1_u003b((&param_116));
    anchor = _e177;
    let _e178 = level_8;
    param_117 = _e178;
    let _e179 = levelOrigin_u0028_u1_u003b((&param_117));
    eps = (_e179.w * 0.004f);
    let _e182 = anchor;
    param_118 = _e182;
    let _e183 = finite3_u0028_vf3_u003b((&param_118));
    let _e184 = !(_e183);
    phi_3182_ = _e184;
    if !(_e184) {
        let _e186 = spacing;
        param_119 = _e186;
        let _e187 = finite3_u0028_vf3_u003b((&param_119));
        phi_3182_ = !(_e187);
    }
    let _e190 = phi_3182_;
    phi_3189_ = _e190;
    if !(_e190) {
        let _e192 = spacing;
        phi_3189_ = any((_e192 <= vec3<f32>(0f, 0f, 0f)));
    }
    let _e196 = phi_3189_;
    phi_3196_ = _e196;
    if !(_e196) {
        let _e198 = eps;
        phi_3196_ = !((_e198 > 0f));
    }
    let _e202 = phi_3196_;
    phi_3203_ = _e202;
    if !(_e202) {
        let _e204 = eps;
        param_120 = _e204;
        let _e205 = infiniteBits_u0028_f1_u003b((&param_120));
        phi_3203_ = _e205;
    }
    let _e207 = phi_3203_;
    if _e207 {
        return;
    }
    let _e208 = level_8;
    let _e211 = unnamed_2.rows[_e208];
    origin_1 = bitcast<vec3<f32>>(_e211.xyz);
    let _e214 = level_8;
    param_121 = _e214;
    let _e215 = levelOrigin_u0028_u1_u003b((&param_121));
    let _e217 = origin_1;
    let _e219 = spacing;
    translation = round(((_e215.xyz - _e217) / _e219));
    let _e222 = translation;
    param_122 = _e222;
    let _e223 = finite3_u0028_vf3_u003b((&param_122));
    let _e224 = !(_e223);
    phi_3236_ = _e224;
    if !(_e224) {
        let _e226 = translation;
        phi_3236_ = any((abs(_e226) > vec3<f32>(4194304f, 4194304f, 4194304f)));
    }
    let _e231 = phi_3236_;
    if _e231 {
        return;
    }
    let _e232 = translation;
    let _e234 = (*logical_3);
    absolute_1 = (vec3<i32>(_e232) + _e234);
    let _e237 = absolute_1[0u];
    let _e241 = absolute_1[1u];
    let _e247 = absolute_1[2u];
    parity = ((bitcast<u32>((_e237 & 1i)) + (2u * bitcast<u32>((_e241 & 1i)))) + (4u * bitcast<u32>((_e247 & 1i))));
    border = 0u;
    k_5 = 0u;
    loop {
        let _e252 = k_5;
        if (_e252 < 3u) {
            let _e254 = k_5;
            let _e256 = (*logical_3)[_e254];
            if (_e256 == 0i) {
                let _e258 = k_5;
                let _e262 = border;
                border = (_e262 | (1u << bitcast<u32>((2u * _e258))));
            }
            let _e264 = k_5;
            let _e266 = (*logical_3)[_e264];
            let _e267 = gridSize_u0028_();
            let _e268 = k_5;
            if (_e266 == (bitcast<i32>(select(select(_e267[0u], _e267[1u], (1u == _e268)), _e267[2u], (2u == _e268))) - 1i)) {
                let _e282 = k_5;
                let _e286 = border;
                border = (_e286 | (2u << bitcast<u32>((2u * _e282))));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e288 = k_5;
            k_5 = (_e288 + bitcast<u32>(1i));
        }
    }
    let _e293 = unnamed.frame[0u];
    fresh = (_e293 == 0u);
    let _e295 = fresh;
    phi_3314_ = _e295;
    if !(_e295) {
        let _e297 = border;
        let _e298 = at_3;
        let _e303 = unnamed_2.rows[(_e298 + 1u)][1u];
        phi_3314_ = (_e297 != _e303);
    }
    let _e306 = phi_3314_;
    phi_3319_ = _e306;
    if !(_e306) {
        let _e308 = geometryChanged_u0028_();
        phi_3319_ = _e308;
    }
    let _e310 = phi_3319_;
    if _e310 {
        let _e311 = at_3;
        unnamed_2.rows[(_e311 + 1u)][0u] = 1u;
    }
    let _e316 = at_3;
    let _e318 = border;
    unnamed_2.rows[(_e316 + 1u)][1u] = _e318;
    let _e322 = fresh;
    let _e323 = !(_e322);
    phi_3340_ = _e323;
    if _e323 {
        let _e324 = (*probe_1);
        let _e330 = unnamed_3.atlas[((_e324 * 321u) + 320u)][3u];
        phi_3340_ = (_e330 > 0f);
    }
    let _e333 = phi_3340_;
    activeState = select(0u, 1u, _e333);
    let _e335 = activeState;
    let _e336 = at_3;
    let _e341 = unnamed_2.rows[(_e336 + 1u)][2u];
    if (_e335 != _e341) {
        let _e343 = at_3;
        unnamed_2.rows[_e343][3u] = 2u;
    }
    let _e347 = at_3;
    let _e349 = activeState;
    unnamed_2.rows[(_e347 + 1u)][2u] = _e349;
    let _e353 = parity;
    let _e356 = unnamed.frame[0u];
    let _e358 = (_e353 != (_e356 & 7u));
    phi_3370_ = _e358;
    if !(_e358) {
        let _e360 = at_3;
        let _e365 = unnamed_2.rows[(_e360 + 1u)][0u];
        phi_3370_ = (_e365 == 0u);
    }
    let _e368 = phi_3370_;
    if _e368 {
        return;
    }
    let _e369 = at_3;
    unnamed_2.rows[(_e369 + 1u)][0u] = 0u;
    let _e374 = (*probe_1);
    let _e379 = unnamed_3.atlas[((_e374 * 321u) + 320u)];
    old_1 = _e379.xyz;
    let _e381 = fresh;
    phi_3392_ = _e381;
    if !(_e381) {
        let _e383 = old_1;
        param_123 = _e383;
        let _e384 = finite3_u0028_vf3_u003b((&param_123));
        phi_3392_ = !(_e384);
    }
    let _e387 = phi_3392_;
    if _e387 {
        old_1 = vec3<f32>(0f, 0f, 0f);
    }
    let _e388 = (*logical_3);
    cellCoord = _e388;
    let _e389 = absolute_1;
    lattice = _e389;
    let _e390 = old_1;
    previousOffset = _e390;
    let _e391 = (*probe_1);
    requested = (_e391 + 1u);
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
    var phi_3429_: bool;
    var phi_3430_: bool;

    sdfUnknown = false;
    let _e129 = gridSize_u0028_();
    depth = ((_e129.z + 1u) / 2u);
    let _e134 = gl_WorkGroupIDArg[2u];
    let _e135 = depth;
    level_9 = (_e134 / _e135);
    let _e137 = level_9;
    let _e138 = (_e137 > 1u);
    phi_3430_ = _e138;
    if !(_e138) {
        let _e140 = level_9;
        let _e141 = (_e140 != 0u);
        phi_3429_ = _e141;
        if _e141 {
            let _e144 = unnamed.frame[3u];
            phi_3429_ = (_e144 == 0u);
        }
        let _e147 = phi_3429_;
        phi_3430_ = _e147;
    }
    let _e149 = phi_3430_;
    if _e149 {
        return;
    }
    slots_4 = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e155 = gl_LocalInvocationIndex_1;
    lane_1 = _e155;
    let _e156 = lane_1;
    if (_e156 == 0u) {
        requested = 0u;
    }
    workgroupBarrier();
    let _e158 = lane_1;
    if (_e158 < 8u) {
        let _e160 = gl_WorkGroupIDArg;
        let _e162 = bitcast<vec2<i32>>(_e160.xy);
        let _e164 = gl_WorkGroupIDArg[2u];
        let _e165 = depth;
        block = vec3<i32>(_e162.x, _e162.y, bitcast<i32>((_e164 % _e165)));
        let _e171 = block;
        let _e174 = lane_1;
        param_124 = _e174;
        let _e175 = corner_u0028_u1_u003b((&param_124));
        logical_4 = ((vec3(2i) * _e171) + _e175);
        let _e177 = logical_4;
        param_125 = _e177;
        let _e178 = inGrid_u0028_vi3_u003b((&param_125));
        if _e178 {
            let _e179 = logical_4;
            param_126 = bitcast<vec3<u32>>(_e179);
            let _e181 = level_9;
            param_127 = _e181;
            let _e182 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_126), (&param_127));
            param_128 = _e182;
            let _e183 = slots_4;
            param_129 = _e183;
            let _e184 = logical_4;
            param_130 = _e184;
            schedule_u0028_u1_u003b_u1_u003b_vi3_u003b((&param_128), (&param_129), (&param_130));
        }
    }
    workgroupBarrier();
    let _e185 = requested;
    param_131 = _e185;
    let _e186 = ddgiUniform_u0028_u1_u003b((&param_131));
    if (_e186 == 0u) {
        return;
    }
    let _e188 = requested;
    probe_2 = (_e188 - 1u);
    let _e190 = level_9;
    param_132 = _e190;
    let _e191 = levelStep_u0028_u1_u003b((&param_132));
    spacing = _e191.xyz;
    let _e193 = level_9;
    param_133 = _e193;
    let _e194 = levelStep_u0028_u1_u003b((&param_133));
    traceLimit = _e194.w;
    let _e196 = probe_2;
    param_134 = _e196;
    let _e197 = gridPosition_u0028_u1_u003b((&param_134));
    anchor = _e197;
    let _e198 = level_9;
    param_135 = _e198;
    let _e199 = levelOrigin_u0028_u1_u003b((&param_135));
    eps = (_e199.w * 0.004f);
    let _e202 = level_9;
    param_136 = _e202;
    let _e203 = levelOrigin_u0028_u1_u003b((&param_136));
    let _e204 = probe_2;
    param_137 = _e204;
    let _e205 = level_9;
    param_138 = _e205;
    let _e206 = slots_4;
    param_139 = _e206;
    let _e207 = cellCoord;
    param_140 = _e207;
    let _e208 = lattice;
    param_141 = _e208;
    let _e209 = previousOffset;
    param_142 = _e209;
    param_143 = _e203.w;
    place_u0028_u1_u003b_u1_u003b_u1_u003b_vi3_u003b_vi3_u003b_vf3_u003b_f1_u003b((&param_137), (&param_138), (&param_139), (&param_140), (&param_141), (&param_142), (&param_143));
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    main_1(gl_WorkGroupID);
}
