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

struct Selection {
    keys: array<vec2<u32>>,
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

var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> ddgiDecision: u32;
@group(0) @binding(0)
var<storage> unnamed: Frame;
var<private> gl_LocalInvocationID_1: vec3<u32>;
var<workgroup> total: atomic<u32>;
@group(0) @binding(2)
var<storage> unnamed_1: Selection;
var<private> gl_WorkGroupID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: RegionalState;
var<private> gl_NumWorkGroups_1: vec3<u32>;
var<workgroup> usable: atomic<u32>;
var<workgroup> eligible: atomic<u32>;
var<workgroup> settled: atomic<u32>;
var<workgroup> requested: atomic<u32>;
var<workgroup> votes: array<atomic<u32>, 2>;
var<workgroup> low: array<atomic<u32>, 6>;
var<workgroup> high: array<atomic<u32>, 6>;
var<workgroup> elapsed: f32;
var<workgroup> floorGain: f32;

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e67 = gl_LocalInvocationIndex_1;
    if (_e67 == 0u) {
        let _e69 = (*value);
        ddgiDecision = _e69;
    }
    let _e70 = workgroupUniformLoad(&ddgiDecision); result = _e70;
    let _e71 = result;
    return _e71;
}

fn sumCount_u0028_u1_u003b(value_1: ptr<function, u32>) -> u32 {
    var result_1: u32;
    var param: u32;

    let _e69 = gl_LocalInvocationID_1[0u];
    if (_e69 == 0u) {
        atomicStore((&total), 0u);
    }
    workgroupBarrier();
    let _e71 = (*value_1);
    let _e72 = atomicAdd((&total), _e71);
    workgroupBarrier();
    let _e73 = atomicLoad((&total));
    param = _e73;
    let _e74 = ddgiUniform_u0028_u1_u003b((&param));
    result_1 = _e74;
    workgroupBarrier();
    let _e75 = result_1;
    return _e75;
}

fn cutoff_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b(first: ptr<function, u32>, n: ptr<function, u32>, mask: ptr<function, u32>, cap: ptr<function, u32>, requests: ptr<function, u32>) -> vec2<u32> {
    var lane: u32;
    var lo: u32;
    var hi: u32;
    var older: u32;
    var mid: u32;
    var count: u32;
    var i: u32;
    var key: vec2<u32>;
    var through: u32;
    var param_1: u32;
    var begin: u32;
    var end: u32;
    var left: u32;
    var mid_1: u32;
    var count_1: u32;
    var i_1: u32;
    var key_1: vec2<u32>;
    var ties: u32;
    var param_2: u32;
    var phi_247_: bool;
    var phi_319_: bool;

    let _e89 = (*cap);
    if (_e89 == 0u) {
        return vec2<u32>(0u, 0u);
    }
    let _e91 = (*requests);
    let _e92 = (*cap);
    if (_e91 <= _e92) {
        let _e94 = (*n);
        return vec2<u32>(4294967295u, _e94);
    }
    let _e97 = gl_LocalInvocationID_1[0u];
    lane = _e97;
    lo = 0u;
    let _e100 = unnamed.frame[0u];
    hi = _e100;
    older = 0u;
    loop {
        let _e101 = lo;
        let _e102 = hi;
        if (_e101 < _e102) {
            let _e104 = lo;
            let _e105 = hi;
            let _e106 = lo;
            mid = (_e104 + ((_e105 - _e106) / 2u));
            count = 0u;
            let _e110 = lane;
            i = _e110;
            loop {
                let _e111 = i;
                let _e112 = (*n);
                if (_e111 < _e112) {
                    let _e114 = (*first);
                    let _e115 = i;
                    let _e119 = unnamed_1.keys[(_e114 + _e115)];
                    key = _e119;
                    let _e121 = key[0u];
                    let _e122 = (*mask);
                    let _e124 = ((_e121 & _e122) != 0u);
                    phi_247_ = _e124;
                    if _e124 {
                        let _e126 = key[1u];
                        let _e127 = mid;
                        phi_247_ = (_e126 <= _e127);
                    }
                    let _e130 = phi_247_;
                    let _e132 = count;
                    count = (_e132 + select(0u, 1u, _e130));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e134 = i;
                    i = (_e134 + 128u);
                }
            }
            let _e136 = count;
            param_1 = _e136;
            let _e137 = sumCount_u0028_u1_u003b((&param_1));
            through = _e137;
            let _e138 = through;
            let _e139 = (*cap);
            if (_e138 >= _e139) {
                let _e141 = mid;
                hi = _e141;
            } else {
                let _e142 = mid;
                lo = (_e142 + 1u);
                let _e144 = through;
                older = _e144;
            }
            continue;
        } else {
            break;
        }
    }
    begin = 0u;
    let _e145 = (*n);
    end = _e145;
    let _e146 = (*cap);
    let _e147 = older;
    left = (_e146 - _e147);
    loop {
        let _e149 = end;
        let _e150 = begin;
        if ((_e149 - _e150) > 1u) {
            let _e153 = begin;
            let _e154 = end;
            mid_1 = ((_e153 + _e154) / 2u);
            count_1 = 0u;
            let _e157 = begin;
            let _e158 = lane;
            i_1 = (_e157 + _e158);
            loop {
                let _e160 = i_1;
                let _e161 = mid_1;
                if (_e160 < _e161) {
                    let _e163 = (*first);
                    let _e164 = i_1;
                    let _e168 = unnamed_1.keys[(_e163 + _e164)];
                    key_1 = _e168;
                    let _e170 = key_1[0u];
                    let _e171 = (*mask);
                    let _e173 = ((_e170 & _e171) != 0u);
                    phi_319_ = _e173;
                    if _e173 {
                        let _e175 = key_1[1u];
                        let _e176 = lo;
                        phi_319_ = (_e175 == _e176);
                    }
                    let _e179 = phi_319_;
                    let _e181 = count_1;
                    count_1 = (_e181 + select(0u, 1u, _e179));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e183 = i_1;
                    i_1 = (_e183 + 128u);
                }
            }
            let _e185 = count_1;
            param_2 = _e185;
            let _e186 = sumCount_u0028_u1_u003b((&param_2));
            ties = _e186;
            let _e187 = ties;
            let _e188 = left;
            if (_e187 >= _e188) {
                let _e190 = mid_1;
                end = _e190;
            } else {
                let _e191 = mid_1;
                begin = _e191;
                let _e192 = ties;
                let _e193 = left;
                left = (_e193 - _e192);
            }
            continue;
        } else {
            break;
        }
    }
    let _e195 = lo;
    let _e196 = end;
    return vec2<u32>(_e195, _e196);
}

fn staggerUpdates_u0028_u1_u003b(level: ptr<function, u32>) -> bool {
    var local: u32;

    let _e67 = (*level);
    if (_e67 == 0u) {
        let _e71 = unnamed.nearRing[3u];
        local = _e71;
    } else {
        let _e74 = unnamed.farRing[3u];
        local = _e74;
    }
    let _e75 = local;
    return (_e75 != 0u);
}

fn levelStep_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_1: vec4<f32>;

    let _e67 = (*level_1);
    if (_e67 == 0u) {
        let _e70 = unnamed.stepLimit;
        local_1 = _e70;
    } else {
        let _e72 = unnamed.farStepLimit;
        local_1 = _e72;
    }
    let _e73 = local_1;
    return _e73;
}

fn regionCorner_u0028_u1_u003b_vu3_u003b(c: ptr<function, u32>, dims: ptr<function, vec3<u32>>) -> vec3<u32> {
    let _e67 = (*c);
    let _e69 = (*dims)[0u];
    let _e71 = (*c);
    let _e73 = (*dims)[0u];
    let _e76 = (*dims)[1u];
    let _e78 = (*c);
    let _e80 = (*dims)[0u];
    let _e82 = (*dims)[1u];
    return (vec3(4u) * vec3<u32>((_e67 % _e69), ((_e71 / _e73) % _e76), (_e78 / (_e80 * _e82))));
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e66 = unnamed.counts;
    return clamp(_e66.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e66 = gridSize_u0028_();
    s = _e66;
    let _e68 = s[0u];
    let _e70 = s[1u];
    let _e73 = s[2u];
    return ((_e68 * _e70) * _e73);
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>, gl_NumWorkGroupsArg: vec3<u32>) {
    var level_2: u32;
    var j: u32;
    var n_1: u32;
    var slots: u32;
    var first_1: u32;
    var dims_1: vec3<u32>;
    var activeCount: u32;
    var settledCount: u32;
    var localCount: u32;
    var c_1: u32;
    var flags: u32;
    var signIndex: u32;
    var corner: vec3<u32>;
    var param_3: u32;
    var param_4: vec3<u32>;
    var axis: u32;
    var signVote: i32;
    var s_1: u32;
    var spread: bool;
    var i_2: u32;
    var param_5: u32;
    var d: vec4<f32>;
    var local_2: vec4<f32>;
    var polarity: f32;
    var local_3: f32;
    var local_4: f32;
    var local_5: f32;
    var dt: f32;
    var local_6: f32;
    var t: f32;
    var broad: bool;
    var cap_1: u32;
    var param_6: u32;
    var local_7: u32;
    var limit: vec2<u32>;
    var param_7: u32;
    var param_8: u32;
    var param_9: u32;
    var param_10: u32;
    var param_11: u32;
    var param_12: u32;
    var param_13: u32;
    var phi_382_: bool;
    var phi_393_: bool;
    var phi_402_: bool;
    var phi_601_: bool;
    var phi_611_: bool;
    var phi_623_: bool;
    var phi_734_: bool;

    let _e108 = gl_WorkGroupIDArg[0u];
    level_2 = _e108;
    let _e110 = gl_LocalInvocationID_1[0u];
    j = _e110;
    let _e111 = levelSize_u0028_();
    n_1 = _e111;
    slots = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.probes))));
    let _e116 = level_2;
    let _e117 = (_e116 >= 2u);
    phi_382_ = _e117;
    if !(_e117) {
        let _e119 = slots;
        let _e120 = n_1;
        let _e122 = gl_NumWorkGroupsArg[0u];
        phi_382_ = (_e119 != (_e120 * _e122));
    }
    let _e126 = phi_382_;
    phi_393_ = _e126;
    if !(_e126) {
        let _e132 = slots;
        phi_393_ = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))) < (_e132 + 177u));
    }
    let _e136 = phi_393_;
    phi_402_ = _e136;
    if !(_e136) {
        let _e142 = slots;
        phi_402_ = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.keys)))) < _e142);
    }
    let _e145 = phi_402_;
    if _e145 {
        return;
    }
    let _e146 = level_2;
    let _e147 = n_1;
    first_1 = (_e146 * _e147);
    let _e149 = j;
    if (_e149 == 0u) {
        atomicStore((&usable), 0u);
        atomicStore((&eligible), 0u);
        atomicStore((&settled), 0u);
        atomicStore((&requested), 0u);
    }
    let _e151 = j;
    if (_e151 < 2u) {
        let _e153 = j;
        atomicStore((&votes[_e153]), 0u);
    }
    let _e155 = j;
    if (_e155 < 6u) {
        let _e157 = j;
        atomicStore((&low[_e157]), 256u);
        let _e159 = j;
        atomicStore((&high[_e159]), 0u);
    }
    workgroupBarrier();
    let _e161 = gridSize_u0028_();
    dims_1 = ((_e161 + vec3(3u)) / vec3(4u));
    activeCount = 0u;
    settledCount = 0u;
    localCount = 0u;
    let _e166 = j;
    c_1 = _e166;
    loop {
        let _e167 = c_1;
        let _e168 = n_1;
        if (_e167 < _e168) {
            let _e170 = first_1;
            let _e171 = c_1;
            let _e176 = unnamed_1.keys[(_e170 + _e171)][0u];
            flags = _e176;
            let _e177 = flags;
            let _e181 = activeCount;
            activeCount = (_e181 + select(0u, 1u, ((_e177 & 1u) != 0u)));
            let _e183 = flags;
            let _e187 = settledCount;
            settledCount = (_e187 + select(0u, 1u, ((_e183 & 32u) != 0u)));
            let _e189 = flags;
            let _e193 = localCount;
            localCount = (_e193 + select(0u, 1u, ((_e189 & 2u) != 0u)));
            let _e195 = flags;
            if ((_e195 & 4u) == 0u) {
                continue;
            }
            let _e198 = atomicAdd((&usable), 1u);
            let _e199 = flags;
            if ((_e199 & 24u) == 0u) {
                continue;
            }
            let _e202 = flags;
            signIndex = select(1u, 0u, ((_e202 & 8u) != 0u));
            let _e206 = c_1;
            param_3 = _e206;
            let _e207 = dims_1;
            param_4 = _e207;
            let _e208 = regionCorner_u0028_u1_u003b_vu3_u003b((&param_3), (&param_4));
            corner = _e208;
            let _e209 = signIndex;
            let _e211 = atomicAdd((&votes[_e209]), 1u);
            axis = 0u;
            loop {
                let _e212 = axis;
                if (_e212 < 3u) {
                    let _e214 = signIndex;
                    let _e216 = axis;
                    let _e219 = axis;
                    let _e221 = corner[_e219];
                    let _e222 = atomicMin((&low[((3u * _e214) + _e216)]), _e221);
                    let _e223 = signIndex;
                    let _e225 = axis;
                    let _e228 = axis;
                    let _e230 = corner[_e228];
                    let _e231 = atomicMax((&high[((3u * _e223) + _e225)]), _e230);
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e232 = axis;
                    axis = (_e232 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e235 = c_1;
            c_1 = (_e235 + 128u);
        }
    }
    let _e237 = activeCount;
    let _e238 = atomicAdd((&eligible), _e237);
    let _e239 = settledCount;
    let _e240 = atomicAdd((&settled), _e239);
    let _e241 = localCount;
    let _e242 = atomicAdd((&requested), _e241);
    workgroupBarrier();
    let _e243 = j;
    if (_e243 == 0u) {
        signVote = 0i;
        s_1 = 0u;
        loop {
            let _e245 = s_1;
            if (_e245 < 2u) {
                spread = false;
                i_2 = 0u;
                loop {
                    let _e247 = i_2;
                    if (_e247 < 3u) {
                        let _e249 = spread;
                        phi_601_ = _e249;
                        if !(_e249) {
                            let _e251 = s_1;
                            let _e253 = i_2;
                            let _e256 = atomicLoad((&high[((3u * _e251) + _e253)]));
                            let _e258 = s_1;
                            let _e260 = i_2;
                            let _e263 = atomicLoad((&low[((3u * _e258) + _e260)]));
                            let _e266 = level_2;
                            param_5 = _e266;
                            let _e267 = levelStep_u0028_u1_u003b((&param_5));
                            let _e268 = i_2;
                            phi_601_ = (((f32(_e256) - f32(_e263)) * select(select(select(_e267[0u], _e267[1u], (1u == _e268)), _e267[2u], (2u == _e268)), _e267[3u], (3u == _e268))) >= 8f);
                        }
                        let _e286 = phi_601_;
                        spread = _e286;
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e287 = i_2;
                        i_2 = (_e287 + bitcast<u32>(1i));
                    }
                }
                let _e290 = spread;
                phi_611_ = _e290;
                if _e290 {
                    let _e291 = s_1;
                    let _e293 = atomicLoad((&votes[_e291]));
                    phi_611_ = (_e293 >= 3u);
                }
                let _e296 = phi_611_;
                phi_623_ = _e296;
                if _e296 {
                    let _e297 = s_1;
                    let _e299 = atomicLoad((&votes[_e297]));
                    let _e301 = atomicLoad((&usable));
                    phi_623_ = ((100u * _e299) >= (35u * _e301));
                }
                let _e305 = phi_623_;
                if _e305 {
                    let _e306 = s_1;
                    let _e309 = signVote;
                    signVote = (_e309 + select(-1i, 1i, (_e306 == 0u)));
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e311 = s_1;
                s_1 = (_e311 + bitcast<u32>(1i));
            }
        }
        let _e316 = unnamed.frame[0u];
        if (_e316 == 0u) {
            local_2 = vec4<f32>(0f, 0f, 0f, 0f);
        } else {
            let _e318 = level_2;
            let _e321 = unnamed_2.detector[_e318];
            local_2 = _e321;
        }
        let _e322 = local_2;
        d = _e322;
        let _e323 = signVote;
        polarity = f32(_e323);
        let _e325 = signVote;
        if (_e325 == 0i) {
            local_3 = 0f;
        } else {
            let _e328 = d[0u];
            let _e329 = polarity;
            if (_e328 == _e329) {
                let _e332 = d[1u];
                local_4 = min(3f, (_e332 + 1f));
            } else {
                local_4 = 1f;
            }
            let _e335 = local_4;
            local_3 = _e335;
        }
        let _e336 = local_3;
        d[1u] = _e336;
        let _e338 = polarity;
        d[0u] = _e338;
        let _e340 = signVote;
        if (_e340 == 0i) {
            let _e343 = d[3u];
            local_5 = min(30f, (_e343 + 1f));
        } else {
            local_5 = 0f;
        }
        let _e346 = local_5;
        d[3u] = _e346;
        let _e349 = d[3u];
        if (_e349 == 30f) {
            d[2u] = 0f;
        }
        let _e359 = unnamed.plan[((bitcast<i32>(arrayLength((&unnamed.plan))) - 177i) + 163i)];
        dt = bitcast<f32>(_e359);
        let _e363 = unnamed.frame[0u];
        if (_e363 == 0u) {
            local_6 = 2f;
        } else {
            let _e365 = level_2;
            let _e369 = unnamed_2.clockState[_e365][0u];
            let _e371 = dt;
            local_6 = min(2f, (bitcast<f32>(_e369) + _e371));
        }
        let _e374 = local_6;
        elapsed = _e374;
        let _e376 = d[1u];
        let _e377 = (_e376 >= 3f);
        phi_734_ = _e377;
        if _e377 {
            let _e379 = d[2u];
            let _e380 = polarity;
            phi_734_ = (_e379 != _e380);
        }
        let _e383 = phi_734_;
        if _e383 {
            elapsed = 0f;
            let _e384 = polarity;
            d[2u] = _e384;
        }
        let _e386 = level_2;
        let _e387 = d;
        unnamed_2.detector[_e386] = _e387;
        let _e390 = elapsed;
        t = min(1f, (_e390 / 1.9833333f));
        let _e393 = t;
        let _e394 = t;
        floorGain = (0.0035820468f + (0.096417956f * (1f - (_e393 * _e394))));
    }
    workgroupBarrier();
    let _e399 = elapsed;
    broad = (_e399 < 1f);
    let _e401 = level_2;
    param_6 = _e401;
    let _e402 = staggerUpdates_u0028_u1_u003b((&param_6));
    let _e403 = broad;
    if (_e402 && _e403) {
        let _e405 = atomicLoad((&eligible));
        let _e407 = atomicLoad((&settled));
        local_7 = (((2u * _e405) - _e407) / 4u);
    } else {
        let _e410 = atomicLoad((&eligible));
        local_7 = (_e410 / 2u);
    }
    let _e412 = local_7;
    cap_1 = _e412;
    let _e413 = broad;
    let _e415 = cap_1;
    param_7 = _e415;
    let _e416 = ddgiUniform_u0028_u1_u003b((&param_7));
    let _e417 = broad;
    let _e418 = atomicLoad((&eligible));
    let _e419 = atomicLoad((&requested));
    param_8 = select(_e419, _e418, _e417);
    let _e421 = ddgiUniform_u0028_u1_u003b((&param_8));
    let _e422 = first_1;
    param_9 = _e422;
    let _e423 = n_1;
    param_10 = _e423;
    param_11 = select(2u, 1u, _e413);
    param_12 = _e416;
    param_13 = _e421;
    let _e424 = cutoff_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_9), (&param_10), (&param_11), (&param_12), (&param_13));
    limit = _e424;
    let _e425 = j;
    if (_e425 == 0u) {
        let _e427 = level_2;
        let _e428 = elapsed;
        let _e430 = floorGain;
        let _e432 = limit;
        unnamed_2.clockState[_e427] = vec4<u32>(bitcast<u32>(_e428), bitcast<u32>(_e430), _e432.x, _e432.y);
    }
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(num_workgroups) gl_NumWorkGroups: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_NumWorkGroups_1 = gl_NumWorkGroups;
    main_1(gl_WorkGroupID, gl_NumWorkGroups);
}
