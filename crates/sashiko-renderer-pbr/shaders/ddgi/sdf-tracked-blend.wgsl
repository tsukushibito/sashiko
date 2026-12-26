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

struct Ray {
    directionDistance: vec4<f32>,
    indirect: vec4<f32>,
}

struct InputRays {
    rays: array<Ray>,
}

struct History {
    atlas: array<vec4<f32>>,
}

var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> ddgiDecision: u32;
@group(0) @binding(2)
var<storage> unnamed: Frame;
@group(0) @binding(0)
var<storage> unnamed_1: InputRays;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
var<workgroup> invalidClassification: atomic<u32>;
var<workgroup> oldData: vec4<f32>;
var<workgroup> rayDirection: array<vec4<f32>, 256>;
var<workgroup> rayLight: array<vec4<f32>, 256>;

fn foldedIndex_u0028_vu2_u003b_u1_u003b(p: ptr<function, vec2<u32>>, size: ptr<function, u32>) -> u32 {
    var last: u32;
    var xBorder: bool;
    var yBorder: bool;
    var phi_168_: bool;
    var phi_180_: bool;

    let _e67 = (*size);
    last = (_e67 + 1u);
    let _e70 = (*p)[0u];
    let _e71 = (_e70 == 0u);
    phi_168_ = _e71;
    if !(_e71) {
        let _e74 = (*p)[0u];
        let _e75 = last;
        phi_168_ = (_e74 == _e75);
    }
    let _e78 = phi_168_;
    xBorder = _e78;
    let _e80 = (*p)[1u];
    let _e81 = (_e80 == 0u);
    phi_180_ = _e81;
    if !(_e81) {
        let _e84 = (*p)[1u];
        let _e85 = last;
        phi_180_ = (_e84 == _e85);
    }
    let _e88 = phi_180_;
    yBorder = _e88;
    let _e89 = xBorder;
    let _e90 = yBorder;
    if (_e89 && _e90) {
        let _e92 = last;
        let _e93 = (*p);
        let _e96 = (*size);
        (*p) = clamp((vec2(_e92) - _e93), vec2<u32>(1u, 1u), vec2(_e96));
    } else {
        let _e99 = xBorder;
        if _e99 {
            let _e101 = (*p)[0u];
            let _e102 = (*size);
            let _e104 = last;
            let _e106 = (*p)[1u];
            (*p) = vec2<u32>(clamp(_e101, 1u, _e102), (_e104 - _e106));
        } else {
            let _e109 = yBorder;
            if _e109 {
                let _e110 = last;
                let _e112 = (*p)[0u];
                let _e115 = (*p)[1u];
                let _e116 = (*size);
                (*p) = vec2<u32>((_e110 - _e112), clamp(_e115, 1u, _e116));
            }
        }
    }
    let _e120 = (*p)[0u];
    let _e121 = (*size);
    let _e124 = (*p)[1u];
    return (_e120 + ((_e121 + 2u) * _e124));
}

fn maximum_u0028_vf3_u003b(v: ptr<function, vec3<f32>>) -> f32 {
    let _e64 = (*v)[0u];
    let _e66 = (*v)[1u];
    let _e68 = (*v)[2u];
    return max(_e64, max(_e66, _e68));
}

fn nonzeroSign_u0028_vf2_u003b(v_1: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e63 = (*v_1);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e63 >= vec2<f32>(0f, 0f)));
}

fn octDecode_u0028_vf2_u003b(uv: ptr<function, vec2<f32>>) -> vec3<f32> {
    var n: vec3<f32>;
    var param: vec2<f32>;

    let _e65 = (*uv);
    let _e67 = (*uv)[0u];
    let _e71 = (*uv)[1u];
    n = vec3<f32>(_e65.x, _e65.y, ((1f - abs(_e67)) - abs(_e71)));
    let _e78 = n[2u];
    if (_e78 < 0f) {
        let _e80 = n;
        let _e85 = n;
        param = _e85.xy;
        let _e87 = nonzeroSign_u0028_vf2_u003b((&param));
        let _e88 = ((vec2(1f) - abs(_e80.yx)) * _e87);
        n[0u] = _e88.x;
        n[1u] = _e88.y;
    }
    let _e93 = n;
    return normalize(_e93);
}

fn texelDirection_u0028_u1_u003b_u1_u003b(index: ptr<function, u32>, size_1: ptr<function, u32>) -> vec3<f32> {
    var param_1: vec2<f32>;

    let _e65 = (*index);
    let _e66 = (*size_1);
    let _e69 = (*index);
    let _e70 = (*size_1);
    let _e76 = (*size_1);
    param_1 = (((vec2<f32>(f32((_e65 % _e66)), f32((_e69 / _e70))) + vec2(0.5f)) * (2f / f32(_e76))) - vec2(1f));
    let _e82 = octDecode_u0028_vf2_u003b((&param_1));
    return _e82;
}

fn interiorIndex_u0028_u1_u003b_u1_u003b(index_1: ptr<function, u32>, size_2: ptr<function, u32>) -> u32 {
    let _e64 = (*index_1);
    let _e65 = (*size_2);
    let _e68 = (*size_2);
    let _e71 = (*index_1);
    let _e72 = (*size_2);
    return (((((_e64 / _e65) + 1u) * (_e68 + 2u)) + (_e71 % _e72)) + 1u);
}

fn classify_u0028_u1_u003b_vf3_u003b(source: ptr<function, u32>, spacing: ptr<function, vec3<f32>>) -> f32 {
    var backs: u32;
    var nearby: bool;
    var i: u32;
    var path: vec4<f32>;
    var phi_355_: bool;
    var phi_356_: bool;

    backs = 0u;
    nearby = false;
    i = 0u;
    loop {
        let _e68 = i;
        if (_e68 < 32u) {
            let _e70 = (*source);
            let _e71 = i;
            let _e76 = unnamed_1.rays[(_e70 + _e71)].directionDistance;
            path = _e76;
            let _e78 = path[3u];
            let _e81 = backs;
            backs = (_e81 + select(0u, 1u, (_e78 < 0f)));
            let _e83 = nearby;
            phi_356_ = _e83;
            if !(_e83) {
                let _e86 = path[3u];
                let _e87 = (_e86 >= 0f);
                phi_355_ = _e87;
                if _e87 {
                    let _e88 = path;
                    let _e92 = path[3u];
                    let _e94 = (*spacing);
                    phi_355_ = all(((abs(_e88.xyz) * _e92) <= _e94));
                }
                let _e98 = phi_355_;
                phi_356_ = _e98;
            }
            let _e100 = phi_356_;
            nearby = _e100;
            continue;
        } else {
            break;
        }
        continuing {
            let _e101 = i;
            i = (_e101 + bitcast<u32>(1i));
        }
    }
    let _e104 = backs;
    let _e106 = nearby;
    return select(-1f, 1f, ((_e104 < 8u) && _e106));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local: vec4<f32>;

    let _e64 = (*level);
    if (_e64 == 0u) {
        let _e67 = unnamed.stepLimit;
        local = _e67;
    } else {
        let _e69 = unnamed.farStepLimit;
        local = _e69;
    }
    let _e70 = local;
    return _e70;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e63 = unnamed.counts;
    return clamp(_e63.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e63 = gridSize_u0028_();
    s = _e63;
    let _e65 = s[0u];
    let _e67 = s[1u];
    let _e70 = s[2u];
    return ((_e65 * _e67) * _e70);
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e64 = gl_LocalInvocationIndex_1;
    if (_e64 == 0u) {
        let _e66 = (*value);
        ddgiDecision = _e66;
    }
    let _e67 = workgroupUniformLoad(&ddgiDecision); result = _e67;
    let _e68 = result;
    return _e68;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var probe: u32;
    var bin: u32;
    var lane: u32;
    var slots: u32;
    var base: u32;
    var source_1: u32;
    var i_1: u32;
    var param_2: u32;
    var spacing_1: vec3<f32>;
    var param_3: u32;
    var activeStatus: f32;
    var param_4: u32;
    var param_5: vec3<f32>;
    var param_6: u32;
    var i_2: u32;
    var ray: Ray;
    var backs_1: u32;
    var i_3: u32;
    var lit: bool;
    var maxDistance: f32;
    var tile: u32;
    var light: bool;
    var size_3: u32;
    var limit: u32;
    var start: u32;
    var i_4: u32;
    var where_: u32;
    var param_7: u32;
    var param_8: u32;
    var previous: vec3<f32>;
    var local_1: vec3<f32>;
    var next: vec3<f32>;
    var cv: f32;
    var n_1: vec3<f32>;
    var param_9: u32;
    var param_10: u32;
    var sum: vec3<f32>;
    var weightSum: f32;
    var r: u32;
    var path_1: vec4<f32>;
    var cosine: f32;
    var w: f32;
    var local_2: f32;
    var t: f32;
    var local_3: vec3<f32>;
    var sampleValue: vec3<f32>;
    var keep: f32;
    var delta: vec3<f32>;
    var param_11: vec3<f32>;
    var stepValue: vec3<f32>;
    var param_12: vec3<f32>;
    var param_13: vec3<f32>;
    var tile_1: u32;
    var size_4: u32;
    var stride: u32;
    var start_1: u32;
    var i_5: u32;
    var src: u32;
    var param_14: vec2<u32>;
    var param_15: u32;
    var phi_419_: bool;
    var phi_445_: bool;
    var phi_694_: bool;
    var phi_707_: bool;

    let _e123 = gl_WorkGroupIDArg[0u];
    probe = _e123;
    let _e125 = gl_LocalInvocationID_1[0u];
    bin = _e125;
    let _e126 = probe;
    lane = _e126;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u);
    let _e132 = slots;
    let _e133 = lane;
    if ((_e132 + _e133) >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        return;
    }
    let _e140 = slots;
    let _e141 = lane;
    let _e145 = unnamed.plan[(_e140 + _e141)];
    probe = _e145;
    let _e146 = probe;
    let _e147 = slots;
    let _e148 = (_e146 >= _e147);
    phi_419_ = _e148;
    if !(_e148) {
        let _e150 = probe;
        let _e153 = unnamed.plan[_e150];
        let _e155 = lane;
        phi_419_ = ((_e153 & 2147483647u) != (_e155 + 1u));
    }
    let _e159 = phi_419_;
    if _e159 {
        return;
    }
    let _e160 = probe;
    base = (_e160 * 321u);
    let _e162 = lane;
    source_1 = (_e162 * 256u);
    let _e164 = bin;
    if (_e164 == 0u) {
        atomicStore((&invalidClassification), 0u);
    }
    workgroupBarrier();
    let _e166 = bin;
    let _e167 = (_e166 < 32u);
    phi_445_ = _e167;
    if _e167 {
        let _e168 = source_1;
        let _e169 = bin;
        let _e175 = unnamed_1.rays[(_e168 + _e169)].indirect[3u];
        phi_445_ = (_e175 < 0f);
    }
    let _e178 = phi_445_;
    if _e178 {
        let _e179 = atomicOr((&invalidClassification), 1u);
    }
    let _e180 = base;
    let _e185 = unnamed_2.atlas[(_e180 + 320u)][3u];
    if (_e185 == 0f) {
        let _e187 = bin;
        i_1 = (32u + _e187);
        loop {
            let _e189 = i_1;
            if (_e189 < 256u) {
                let _e191 = source_1;
                let _e192 = i_1;
                let _e198 = unnamed_1.rays[(_e191 + _e192)].indirect[3u];
                if (_e198 <= 0f) {
                    let _e200 = atomicOr((&invalidClassification), 1u);
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e201 = i_1;
                i_1 = (_e201 + 64u);
            }
        }
    }
    workgroupBarrier();
    let _e203 = atomicLoad((&invalidClassification));
    param_2 = _e203;
    let _e204 = ddgiUniform_u0028_u1_u003b((&param_2));
    if (_e204 != 0u) {
        return;
    }
    let _e206 = probe;
    let _e207 = levelSize_u0028_();
    param_3 = (_e206 / _e207);
    let _e209 = levelStep_u0028_u1_u003b((&param_3));
    spacing_1 = _e209.xyz;
    let _e211 = bin;
    if (_e211 == 0u) {
        let _e213 = base;
        let _e217 = unnamed_2.atlas[(_e213 + 320u)];
        oldData = _e217;
        let _e218 = source_1;
        param_4 = _e218;
        let _e219 = spacing_1;
        param_5 = _e219;
        let _e220 = classify_u0028_u1_u003b_vf3_u003b((&param_4), (&param_5));
        activeStatus = _e220;
        let _e221 = base;
        let _e224 = oldData[3u];
        let _e226 = activeStatus;
        let _e229 = activeStatus;
        unnamed_2.atlas[(_e221 + 320u)][3u] = select(_e229, 0f, ((_e224 < 0f) && (_e226 > 0f)));
    }
    workgroupBarrier();
    let _e235 = oldData[3u];
    param_6 = select(0u, 1u, (_e235 < 0f));
    let _e238 = ddgiUniform_u0028_u1_u003b((&param_6));
    if (_e238 != 0u) {
        return;
    }
    let _e240 = bin;
    i_2 = (_e240 + 32u);
    loop {
        let _e242 = i_2;
        if (_e242 < 256u) {
            let _e244 = source_1;
            let _e245 = i_2;
            let _e249 = unnamed_1.rays[(_e244 + _e245)];
            ray.directionDistance = _e249.directionDistance;
            ray.indirect = _e249.indirect;
            let _e254 = i_2;
            let _e256 = ray.directionDistance;
            rayDirection[_e254] = _e256;
            let _e258 = i_2;
            let _e260 = ray.indirect;
            rayLight[_e258] = _e260;
            continue;
        } else {
            break;
        }
        continuing {
            let _e262 = i_2;
            i_2 = (_e262 + 64u);
        }
    }
    workgroupBarrier();
    backs_1 = 0u;
    i_3 = 32u;
    loop {
        let _e264 = i_3;
        if (_e264 < 256u) {
            let _e266 = i_3;
            let _e269 = rayDirection[_e266][3u];
            let _e272 = backs_1;
            backs_1 = (_e272 + select(0u, 1u, (_e269 < 0f)));
            continue;
        } else {
            break;
        }
        continuing {
            let _e274 = i_3;
            i_3 = (_e274 + bitcast<u32>(1i));
        }
    }
    let _e277 = backs_1;
    lit = (_e277 < 22u);
    let _e279 = spacing_1;
    maxDistance = (length(_e279) * 1.5f);
    tile = 0u;
    loop {
        let _e282 = tile;
        if (_e282 < 2u) {
            let _e284 = tile;
            light = (_e284 == 0u);
            let _e286 = light;
            size_3 = select(14u, 6u, _e286);
            limit = 256u;
            let _e288 = base;
            let _e289 = light;
            start = (_e288 + select(64u, 0u, _e289));
            let _e292 = bin;
            i_4 = _e292;
            loop {
                let _e293 = i_4;
                let _e294 = size_3;
                let _e295 = size_3;
                if (_e293 < (_e294 * _e295)) {
                    let _e298 = start;
                    let _e299 = i_4;
                    param_7 = _e299;
                    let _e300 = size_3;
                    param_8 = _e300;
                    let _e301 = interiorIndex_u0028_u1_u003b_u1_u003b((&param_7), (&param_8));
                    where_ = (_e298 + _e301);
                    let _e305 = unnamed.frame[0u];
                    if (_e305 == 0u) {
                        local_1 = vec3<f32>(0f, 0f, 0f);
                    } else {
                        let _e307 = where_;
                        let _e310 = unnamed_2.atlas[_e307];
                        local_1 = _e310.xyz;
                    }
                    let _e312 = local_1;
                    previous = _e312;
                    let _e313 = previous;
                    next = _e313;
                    cv = 0f;
                    let _e314 = light;
                    let _e316 = lit;
                    if (!(_e314) || _e316) {
                        let _e318 = i_4;
                        param_9 = _e318;
                        let _e319 = size_3;
                        param_10 = _e319;
                        let _e320 = texelDirection_u0028_u1_u003b_u1_u003b((&param_9), (&param_10));
                        n_1 = _e320;
                        sum = vec3<f32>(0f, 0f, 0f);
                        weightSum = 0f;
                        r = 32u;
                        loop {
                            let _e321 = r;
                            let _e322 = limit;
                            if (_e321 < _e322) {
                                let _e324 = r;
                                let _e326 = rayDirection[_e324];
                                path_1 = _e326;
                                let _e327 = n_1;
                                let _e328 = path_1;
                                cosine = max(0f, dot(_e327, _e328.xyz));
                                let _e332 = light;
                                phi_694_ = _e332;
                                if _e332 {
                                    let _e333 = r;
                                    let _e336 = rayLight[_e333][3u];
                                    phi_694_ = (_e336 <= 0f);
                                }
                                let _e339 = phi_694_;
                                let _e340 = cosine;
                                if (_e339 && (_e340 > 0f)) {
                                    weightSum = 0f;
                                    break;
                                }
                                let _e343 = light;
                                phi_707_ = _e343;
                                if _e343 {
                                    let _e345 = path_1[3u];
                                    phi_707_ = (_e345 < 0f);
                                }
                                let _e348 = phi_707_;
                                if _e348 {
                                    continue;
                                }
                                let _e349 = r;
                                let _e352 = rayLight[_e349][3u];
                                let _e354 = light;
                                if _e354 {
                                    let _e355 = cosine;
                                    local_2 = _e355;
                                } else {
                                    let _e356 = cosine;
                                    local_2 = pow(_e356, 50f);
                                }
                                let _e358 = local_2;
                                w = (abs(_e352) * _e358);
                                let _e361 = path_1[3u];
                                let _e363 = maxDistance;
                                t = min(abs(_e361), _e363);
                                let _e365 = w;
                                let _e366 = light;
                                if _e366 {
                                    let _e367 = r;
                                    let _e369 = rayLight[_e367];
                                    local_3 = _e369.xyz;
                                } else {
                                    let _e371 = t;
                                    let _e372 = t;
                                    let _e373 = t;
                                    local_3 = vec3<f32>(_e371, (_e372 * _e373), 0f);
                                }
                                let _e376 = local_3;
                                let _e378 = sum;
                                sum = (_e378 + (_e376 * _e365));
                                let _e380 = w;
                                let _e381 = weightSum;
                                weightSum = (_e381 + _e380);
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e383 = r;
                                r = (_e383 + bitcast<u32>(1i));
                            }
                        }
                        let _e386 = sum;
                        let _e387 = weightSum;
                        let _e388 = limit;
                        sampleValue = (_e386 * (0.5f / max(_e387, (f32((_e388 - 32u)) * 0.000000001f))));
                        let _e395 = weightSum;
                        if (_e395 > 0f) {
                            let _e397 = previous;
                            let _e398 = previous;
                            keep = select(0.97f, 0f, (dot(_e397, _e398) == 0f));
                            let _e402 = light;
                            if _e402 {
                                let _e403 = sampleValue;
                                sampleValue = pow(max(_e403, vec3<f32>(0f, 0f, 0f)), vec3<f32>(0.2f, 0.2f, 0.2f));
                                let _e406 = sampleValue;
                                let _e407 = previous;
                                delta = (_e406 - _e407);
                                let _e409 = delta;
                                param_11 = -(_e409);
                                let _e411 = maximum_u0028_vf3_u003b((&param_11));
                                if (_e411 > 0.25f) {
                                    let _e413 = keep;
                                    keep = max(0f, (_e413 - 0.75f));
                                }
                                let _e416 = delta;
                                if (dot(_e416, vec3<f32>(0.2126f, 0.7152f, 0.0722f)) > 0.1f) {
                                    let _e419 = delta;
                                    delta = (_e419 * 0.25f);
                                }
                                let _e421 = delta;
                                let _e422 = keep;
                                stepValue = (_e421 * (1f - _e422));
                                let _e425 = sampleValue;
                                param_12 = _e425;
                                let _e426 = maximum_u0028_vf3_u003b((&param_12));
                                let _e427 = previous;
                                param_13 = _e427;
                                let _e428 = maximum_u0028_vf3_u003b((&param_13));
                                if (_e426 < _e428) {
                                    let _e430 = delta;
                                    let _e432 = delta;
                                    let _e434 = stepValue;
                                    stepValue = (sign(_e430) * min(abs(_e432), max(abs(_e434), vec3<f32>(0.0009765625f, 0.0009765625f, 0.0009765625f))));
                                }
                                let _e439 = previous;
                                let _e440 = stepValue;
                                next = (_e439 + _e440);
                            } else {
                                let _e442 = sampleValue;
                                let _e443 = previous;
                                let _e444 = keep;
                                next = mix(_e442, _e443, vec3(_e444));
                            }
                        }
                    }
                    let _e447 = where_;
                    let _e448 = next;
                    unnamed_2.atlas[_e447] = vec4<f32>(_e448.x, _e448.y, _e448.z, 1f);
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e455 = i_4;
                    i_4 = (_e455 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e457 = tile;
            tile = (_e457 + bitcast<u32>(1i));
        }
    }
    storageBarrier();
    workgroupBarrier();
    tile_1 = 0u;
    loop {
        let _e460 = tile_1;
        if (_e460 < 2u) {
            let _e462 = tile_1;
            size_4 = select(14u, 6u, (_e462 == 0u));
            let _e465 = size_4;
            stride = (_e465 + 2u);
            let _e467 = base;
            let _e468 = tile_1;
            start_1 = (_e467 + select(64u, 0u, (_e468 == 0u)));
            let _e472 = bin;
            i_5 = _e472;
            loop {
                let _e473 = i_5;
                let _e474 = stride;
                let _e475 = stride;
                if (_e473 < (_e474 * _e475)) {
                    let _e478 = i_5;
                    let _e479 = stride;
                    let _e481 = i_5;
                    let _e482 = stride;
                    param_14 = vec2<u32>((_e478 % _e479), (_e481 / _e482));
                    let _e485 = size_4;
                    param_15 = _e485;
                    let _e486 = foldedIndex_u0028_vu2_u003b_u1_u003b((&param_14), (&param_15));
                    src = _e486;
                    let _e487 = src;
                    let _e488 = i_5;
                    if (_e487 != _e488) {
                        let _e490 = start_1;
                        let _e491 = i_5;
                        let _e493 = start_1;
                        let _e494 = src;
                        let _e498 = unnamed_2.atlas[(_e493 + _e494)];
                        unnamed_2.atlas[(_e490 + _e491)] = _e498;
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e501 = i_5;
                    i_5 = (_e501 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e503 = tile_1;
            tile_1 = (_e503 + bitcast<u32>(1i));
        }
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    main_1(gl_WorkGroupID);
}
