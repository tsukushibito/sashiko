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

struct Selection {
    keys: array<vec2<u32>>,
}

@group(0) @binding(0)
var<storage> unnamed: Frame;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_1: RegionalState;
var<private> gl_NumWorkGroups_1: vec3<u32>;
@group(0) @binding(2)
var<storage> unnamed_2: Selection;
var<workgroup> usable: atomic<u32>;
var<workgroup> votes: array<atomic<u32>, 2>;
var<workgroup> low: array<atomic<u32>, 6>;
var<workgroup> high: array<atomic<u32>, 6>;
var<workgroup> elapsed: f32;
var<workgroup> floorGain: f32;
var<workgroup> ddgiDecision: u32;

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local: vec4<f32>;

    let _e61 = (*level);
    if (_e61 == 0u) {
        let _e64 = unnamed.stepLimit;
        local = _e64;
    } else {
        let _e66 = unnamed.farStepLimit;
        local = _e66;
    }
    let _e67 = local;
    return _e67;
}

fn regionCorner_u0028_u1_u003b_vu3_u003b(c: ptr<function, u32>, dims: ptr<function, vec3<u32>>) -> vec3<u32> {
    let _e61 = (*c);
    let _e63 = (*dims)[0u];
    let _e65 = (*c);
    let _e67 = (*dims)[0u];
    let _e70 = (*dims)[1u];
    let _e72 = (*c);
    let _e74 = (*dims)[0u];
    let _e76 = (*dims)[1u];
    return (vec3(4u) * vec3<u32>((_e61 % _e63), ((_e65 / _e67) % _e70), (_e72 / (_e74 * _e76))));
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e60 = unnamed.counts;
    return clamp(_e60.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e60 = gridSize_u0028_();
    s = _e60;
    let _e62 = s[0u];
    let _e64 = s[1u];
    let _e67 = s[2u];
    return ((_e62 * _e64) * _e67);
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>, gl_NumWorkGroupsArg: vec3<u32>) {
    var level_1: u32;
    var j: u32;
    var n: u32;
    var slots: u32;
    var first: u32;
    var dims_1: vec3<u32>;
    var c_1: u32;
    var flags: u32;
    var signIndex: u32;
    var corner: vec3<u32>;
    var param: u32;
    var param_1: vec3<u32>;
    var axis: u32;
    var signVote: i32;
    var s_1: u32;
    var spread: bool;
    var i: u32;
    var param_2: u32;
    var d: vec4<f32>;
    var local_1: vec4<f32>;
    var polarity: f32;
    var local_2: f32;
    var local_3: f32;
    var local_4: f32;
    var dt: f32;
    var local_5: f32;
    var power: vec2<f32>;
    var old: vec2<f32>;
    var t: f32;
    var phi_144_: bool;
    var phi_155_: bool;
    var phi_169_: bool;
    var phi_343_: bool;
    var phi_353_: bool;
    var phi_365_: bool;
    var phi_476_: bool;

    let _e89 = gl_WorkGroupIDArg[0u];
    level_1 = _e89;
    let _e91 = gl_LocalInvocationID_1[0u];
    j = _e91;
    let _e92 = levelSize_u0028_();
    n = _e92;
    slots = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.probes))));
    let _e97 = level_1;
    let _e98 = (_e97 >= 2u);
    phi_144_ = _e98;
    if !(_e98) {
        let _e100 = slots;
        let _e101 = n;
        let _e103 = gl_NumWorkGroupsArg[0u];
        phi_144_ = (_e100 != (_e101 * _e103));
    }
    let _e107 = phi_144_;
    phi_155_ = _e107;
    if !(_e107) {
        let _e113 = slots;
        phi_155_ = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))) < (_e113 + 177u));
    }
    let _e117 = phi_155_;
    phi_169_ = _e117;
    if !(_e117) {
        let _e123 = slots;
        phi_169_ = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.keys)))) < _e123);
    }
    let _e126 = phi_169_;
    if _e126 {
        return;
    }
    let _e127 = level_1;
    let _e128 = n;
    first = (_e127 * _e128);
    let _e130 = j;
    if (_e130 == 0u) {
        atomicStore((&usable), 0u);
    }
    let _e132 = j;
    if (_e132 < 2u) {
        let _e134 = j;
        atomicStore((&votes[_e134]), 0u);
    }
    let _e136 = j;
    if (_e136 < 6u) {
        let _e138 = j;
        atomicStore((&low[_e138]), 256u);
        let _e140 = j;
        atomicStore((&high[_e140]), 0u);
    }
    workgroupBarrier();
    let _e142 = gridSize_u0028_();
    dims_1 = ((_e142 + vec3(3u)) / vec3(4u));
    let _e147 = j;
    c_1 = _e147;
    loop {
        let _e148 = c_1;
        let _e149 = n;
        if (_e148 < _e149) {
            let _e151 = first;
            let _e152 = c_1;
            let _e157 = unnamed_2.keys[(_e151 + _e152)][0u];
            flags = _e157;
            let _e158 = flags;
            if ((_e158 & 4u) == 0u) {
                continue;
            }
            let _e161 = atomicAdd((&usable), 1u);
            let _e162 = flags;
            if ((_e162 & 24u) == 0u) {
                continue;
            }
            let _e165 = flags;
            signIndex = select(1u, 0u, ((_e165 & 8u) != 0u));
            let _e169 = c_1;
            param = _e169;
            let _e170 = dims_1;
            param_1 = _e170;
            let _e171 = regionCorner_u0028_u1_u003b_vu3_u003b((&param), (&param_1));
            corner = _e171;
            let _e172 = signIndex;
            let _e174 = atomicAdd((&votes[_e172]), 1u);
            axis = 0u;
            loop {
                let _e175 = axis;
                if (_e175 < 3u) {
                    let _e177 = signIndex;
                    let _e179 = axis;
                    let _e182 = axis;
                    let _e184 = corner[_e182];
                    let _e185 = atomicMin((&low[((3u * _e177) + _e179)]), _e184);
                    let _e186 = signIndex;
                    let _e188 = axis;
                    let _e191 = axis;
                    let _e193 = corner[_e191];
                    let _e194 = atomicMax((&high[((3u * _e186) + _e188)]), _e193);
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e195 = axis;
                    axis = (_e195 + bitcast<u32>(1i));
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e198 = c_1;
            c_1 = (_e198 + 128u);
        }
    }
    workgroupBarrier();
    let _e200 = j;
    if (_e200 == 0u) {
        signVote = 0i;
        s_1 = 0u;
        loop {
            let _e202 = s_1;
            if (_e202 < 2u) {
                spread = false;
                i = 0u;
                loop {
                    let _e204 = i;
                    if (_e204 < 3u) {
                        let _e206 = spread;
                        phi_343_ = _e206;
                        if !(_e206) {
                            let _e208 = s_1;
                            let _e210 = i;
                            let _e213 = atomicLoad((&high[((3u * _e208) + _e210)]));
                            let _e215 = s_1;
                            let _e217 = i;
                            let _e220 = atomicLoad((&low[((3u * _e215) + _e217)]));
                            let _e223 = level_1;
                            param_2 = _e223;
                            let _e224 = levelStep_u0028_u1_u003b((&param_2));
                            let _e225 = i;
                            phi_343_ = (((f32(_e213) - f32(_e220)) * select(select(select(_e224[0u], _e224[1u], (1u == _e225)), _e224[2u], (2u == _e225)), _e224[3u], (3u == _e225))) >= 8f);
                        }
                        let _e243 = phi_343_;
                        spread = _e243;
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e244 = i;
                        i = (_e244 + bitcast<u32>(1i));
                    }
                }
                let _e247 = spread;
                phi_353_ = _e247;
                if _e247 {
                    let _e248 = s_1;
                    let _e250 = atomicLoad((&votes[_e248]));
                    phi_353_ = (_e250 >= 3u);
                }
                let _e253 = phi_353_;
                phi_365_ = _e253;
                if _e253 {
                    let _e254 = s_1;
                    let _e256 = atomicLoad((&votes[_e254]));
                    let _e258 = atomicLoad((&usable));
                    phi_365_ = ((100u * _e256) >= (35u * _e258));
                }
                let _e262 = phi_365_;
                if _e262 {
                    let _e263 = s_1;
                    let _e266 = signVote;
                    signVote = (_e266 + select(-1i, 1i, (_e263 == 0u)));
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e268 = s_1;
                s_1 = (_e268 + bitcast<u32>(1i));
            }
        }
        let _e273 = unnamed.frame[0u];
        if (_e273 == 0u) {
            local_1 = vec4<f32>(0f, 0f, 0f, 0f);
        } else {
            let _e275 = level_1;
            let _e278 = unnamed_1.detector[_e275];
            local_1 = _e278;
        }
        let _e279 = local_1;
        d = _e279;
        let _e280 = signVote;
        polarity = f32(_e280);
        let _e282 = signVote;
        if (_e282 == 0i) {
            local_2 = 0f;
        } else {
            let _e285 = d[0u];
            let _e286 = polarity;
            if (_e285 == _e286) {
                let _e289 = d[1u];
                local_3 = min(3f, (_e289 + 1f));
            } else {
                local_3 = 1f;
            }
            let _e292 = local_3;
            local_2 = _e292;
        }
        let _e293 = local_2;
        d[1u] = _e293;
        let _e295 = polarity;
        d[0u] = _e295;
        let _e297 = signVote;
        if (_e297 == 0i) {
            let _e300 = d[3u];
            local_4 = min(30f, (_e300 + 1f));
        } else {
            local_4 = 0f;
        }
        let _e303 = local_4;
        d[3u] = _e303;
        let _e306 = d[3u];
        if (_e306 == 30f) {
            d[2u] = 0f;
        }
        let _e316 = unnamed.plan[((bitcast<i32>(arrayLength((&unnamed.plan))) - 177i) + 163i)];
        dt = bitcast<f32>(_e316);
        let _e320 = unnamed.frame[0u];
        if (_e320 == 0u) {
            local_5 = 2f;
        } else {
            let _e322 = level_1;
            let _e326 = unnamed_1.clockState[_e322][0u];
            let _e328 = dt;
            local_5 = min(2f, (bitcast<f32>(_e326) + _e328));
        }
        let _e331 = local_5;
        elapsed = _e331;
        let _e333 = d[1u];
        let _e334 = (_e333 >= 3f);
        phi_476_ = _e334;
        if _e334 {
            let _e336 = d[2u];
            let _e337 = polarity;
            phi_476_ = (_e336 != _e337);
        }
        let _e340 = phi_476_;
        if _e340 {
            elapsed = 0f;
            let _e341 = polarity;
            d[2u] = _e341;
        }
        let _e343 = level_1;
        let _e344 = d;
        unnamed_1.detector[_e343] = _e344;
        let _e349 = unnamed.sunLuxCount[0u];
        let _e352 = unnamed.sunLuxCount[1u];
        let _e355 = unnamed.sunLuxCount[2u];
        let _e360 = unnamed.sky[0u];
        let _e363 = unnamed.sky[1u];
        let _e366 = unnamed.sky[2u];
        power = vec2<f32>(max(_e349, max(_e352, _e355)), max(_e360, max(_e363, _e366)));
        let _e372 = unnamed.frame[0u];
        if (_e372 != 0u) {
            let _e374 = level_1;
            let _e377 = unnamed_1.clockState[_e374];
            old = bitcast<vec2<f32>>(_e377.zw);
            let _e380 = old;
            let _e381 = power;
            let _e383 = old;
            let _e384 = power;
            if any((min(_e380, _e381) < (max(_e383, _e384) * 0.5f))) {
                elapsed = 0f;
            }
        }
        let _e389 = elapsed;
        t = min(1f, (_e389 / 1.9833333f));
        let _e392 = t;
        let _e393 = t;
        floorGain = (0.0035820468f + (0.17141795f * (1f - (_e392 * _e393))));
        let _e398 = level_1;
        let _e399 = elapsed;
        let _e400 = floorGain;
        let _e401 = power;
        unnamed_1.clockState[_e398] = bitcast<vec4<u32>>(vec4<f32>(_e399, _e400, _e401.x, _e401.y));
    }
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>, @builtin(num_workgroups) gl_NumWorkGroups: vec3<u32>) {
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    gl_NumWorkGroups_1 = gl_NumWorkGroups;
    main_1(gl_WorkGroupID, gl_NumWorkGroups);
}
