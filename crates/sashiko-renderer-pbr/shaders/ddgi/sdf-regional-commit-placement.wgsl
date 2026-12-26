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

struct Placement {
    words: array<u32>,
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

struct History {
    atlas: array<vec4<f32>>,
}

struct Placement_1 {
    words: array<atomic<u32>>,
}

@group(0) @binding(0)
var<storage> unnamed: Frame;
@group(0) @binding(2)
var<storage, read_write> unnamed_1: Placement_1;
@group(0) @binding(3)
var<storage, read_write> unnamed_2: RegionalState;
@group(0) @binding(1)
var<storage, read_write> unnamed_3: History;
var<private> gl_GlobalInvocationID_1: vec3<u32>;
var<workgroup> ddgiDecision: u32;

fn staggerUpdates_u0028_u1_u003b(level: ptr<function, u32>) -> bool {
    var local: u32;

    let _e53 = (*level);
    if (_e53 == 0u) {
        let _e57 = unnamed.nearRing[3u];
        local = _e57;
    } else {
        let _e60 = unnamed.farRing[3u];
        local = _e60;
    }
    let _e61 = local;
    return (_e61 != 0u);
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e52 = unnamed.counts;
    return clamp(_e52.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e52 = gridSize_u0028_();
    s = _e52;
    let _e54 = s[0u];
    let _e56 = s[1u];
    let _e59 = s[2u];
    return ((_e54 * _e56) * _e59);
}

fn applySchedule_u0028_u1_u003b(p: ptr<function, u32>) {
    var n: u32;
    var level_1: u32;
    var clock: vec4<u32>;
    var elapsed: f32;
    var phase: u32;
    var since: u32;
    var status: f32;
    var stable: f32;
    var count: f32;
    var param: u32;
    var period: u32;
    var broad: bool;
    var gain: f32;
    var phi_283_: bool;
    var phi_304_: bool;
    var phi_406_: bool;
    var phi_413_: bool;
    var phi_447_: bool;

    let _e65 = levelSize_u0028_();
    n = _e65;
    let _e66 = (*p);
    let _e67 = n;
    level_1 = (_e66 / _e67);
    let _e69 = level_1;
    let _e70 = (_e69 >= 2u);
    phi_283_ = _e70;
    if !(_e70) {
        let _e72 = (*p);
        phi_283_ = (_e72 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e79 = phi_283_;
    phi_304_ = _e79;
    if !(_e79) {
        let _e81 = (*p);
        phi_304_ = (_e81 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.probes)))));
    }
    let _e88 = phi_304_;
    if _e88 {
        return;
    }
    let _e89 = level_1;
    let _e92 = unnamed_2.clockState[_e89];
    clock = _e92;
    let _e94 = clock[0u];
    elapsed = bitcast<f32>(_e94);
    let _e96 = (*p);
    let _e97 = (*p);
    let _e101 = (*p);
    phase = ((_e96 ^ (_e97 >> bitcast<u32>(3u))) ^ (_e101 >> bitcast<u32>(7u)));
    let _e107 = unnamed.frame[0u];
    let _e108 = (*p);
    let _e113 = unnamed_2.probes[_e108].schedule[2u];
    since = (_e107 - bitcast<u32>(_e113));
    let _e116 = (*p);
    let _e122 = unnamed_3.atlas[((_e116 * 321u) + 320u)][3u];
    status = _e122;
    let _e123 = (*p);
    let _e128 = unnamed_2.probes[_e123].schedule[3u];
    stable = _e128;
    count = 56f;
    let _e129 = level_1;
    param = _e129;
    let _e130 = staggerUpdates_u0028_u1_u003b((&param));
    let _e131 = status;
    let _e134 = since;
    if ((_e130 && (_e131 != 0f)) && (_e134 > 0u)) {
        let _e137 = stable;
        period = select(3u, 16u, (_e137 >= 32f));
        let _e140 = elapsed;
        let _e142 = status;
        broad = ((_e140 < 2f) && (_e142 > 0f));
        let _e145 = broad;
        if _e145 {
            let _e146 = level_1;
            period = select(4u, 2u, (_e146 == 0u));
        } else {
            let _e149 = status;
            let _e151 = stable;
            if ((_e149 > 0f) && (_e151 < 6f)) {
                period = 2u;
            } else {
                let _e154 = status;
                let _e155 = (_e154 > 0f);
                phi_406_ = _e155;
                if _e155 {
                    let _e156 = (*p);
                    let _e161 = unnamed_2.probes[_e156].signal[0u];
                    phi_406_ = (abs(_e161) > 0.5f);
                }
                let _e165 = phi_406_;
                phi_413_ = _e165;
                if _e165 {
                    let _e166 = (*p);
                    let _e171 = unnamed_2.probes[_e166].signal[2u];
                    phi_413_ = (_e171 > 0f);
                }
                let _e174 = phi_413_;
                if _e174 {
                    period = 4u;
                }
            }
        }
        let _e177 = unnamed.frame[0u];
        let _e178 = period;
        let _e180 = phase;
        let _e181 = period;
        let _e184 = since;
        if (((_e177 % _e178) != (_e180 % _e181)) && (_e184 < 16u)) {
            count = -1f;
        } else {
            let _e187 = broad;
            let _e188 = stable;
            let _e190 = (_e187 && (_e188 >= 32f));
            phi_447_ = _e190;
            if _e190 {
                let _e193 = unnamed.frame[0u];
                let _e196 = phase;
                let _e200 = since;
                phi_447_ = (((((_e193 % 16u) + 16u) - (_e196 % 16u)) % 16u) >= _e200);
            }
            let _e203 = phi_447_;
            if _e203 {
                let _e204 = count;
                count = -(_e204);
            }
        }
    }
    let _e207 = clock[1u];
    gain = bitcast<f32>(_e207);
    let _e209 = status;
    let _e211 = stable;
    if ((_e209 > 0f) && (_e211 < 32f)) {
        let _e214 = gain;
        gain = max(_e214, 0.12f);
    }
    let _e216 = (*p);
    let _e217 = count;
    let _e218 = gain;
    let _e219 = vec2<f32>(_e217, _e218);
    unnamed_2.probes[_e216].schedule[0u] = _e219.x;
    unnamed_2.probes[_e216].schedule[1u] = _e219.y;
    return;
}

fn ring_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec3<u32> {
    var local_1: vec4<u32>;

    let _e53 = (*level_2);
    if (_e53 == 0u) {
        let _e56 = unnamed.nearRing;
        local_1 = _e56;
    } else {
        let _e58 = unnamed.farRing;
        local_1 = _e58;
    }
    let _e59 = local_1;
    let _e61 = gridSize_u0028_();
    return (_e59.xyz % _e61);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_3: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p_1: vec3<u32>;
    var param_1: u32;

    let _e56 = gridSize_u0028_();
    s_1 = _e56;
    let _e59 = unnamed.frame[3u];
    if (_e59 == 0u) {
        let _e62 = (*logical)[0u];
        let _e64 = s_1[0u];
        let _e66 = (*logical)[1u];
        let _e68 = s_1[1u];
        let _e70 = (*logical)[2u];
        return (_e62 + (_e64 * (_e66 + (_e68 * _e70))));
    }
    let _e75 = (*logical);
    let _e76 = (*level_3);
    param_1 = _e76;
    let _e77 = ring_u0028_u1_u003b((&param_1));
    let _e79 = s_1;
    p_1 = ((_e75 + _e77) % _e79);
    let _e81 = (*level_3);
    let _e82 = levelSize_u0028_();
    let _e85 = p_1[0u];
    let _e88 = s_1[0u];
    let _e90 = p_1[1u];
    let _e92 = s_1[1u];
    let _e94 = p_1[2u];
    return (((_e81 * _e82) + _e85) + (_e88 * (_e90 + (_e92 * _e94))));
}

fn inGrid_u0028_vi3_u003b(p_2: ptr<function, vec3<i32>>) -> bool {
    var phi_226_: bool;

    let _e52 = (*p_2);
    let _e54 = all((_e52 >= vec3<i32>(0i, 0i, 0i)));
    phi_226_ = _e54;
    if _e54 {
        let _e55 = (*p_2);
        let _e56 = gridSize_u0028_();
        phi_226_ = all((_e55 < bitcast<vec3<i32>>(_e56)));
    }
    let _e61 = phi_226_;
    return _e61;
}

fn logicalCoord_u0028_u1_u003b(slot: ptr<function, u32>) -> vec3<i32> {
    var s_2: vec3<u32>;
    var p_3: vec3<u32>;
    var param_2: u32;

    let _e55 = gridSize_u0028_();
    s_2 = _e55;
    let _e56 = (*slot);
    let _e58 = s_2[0u];
    let _e60 = (*slot);
    let _e62 = s_2[0u];
    let _e65 = s_2[1u];
    let _e67 = (*slot);
    let _e69 = s_2[0u];
    let _e71 = s_2[1u];
    let _e75 = s_2[2u];
    p_3 = vec3<u32>((_e56 % _e58), ((_e60 / _e62) % _e65), ((_e67 / (_e69 * _e71)) % _e75));
    let _e78 = p_3;
    let _e79 = s_2;
    let _e81 = (*slot);
    let _e82 = levelSize_u0028_();
    param_2 = (_e81 / _e82);
    let _e84 = ring_u0028_u1_u003b((&param_2));
    let _e86 = s_2;
    return bitcast<vec3<i32>>((((_e78 + _e79) - _e84) % _e86));
}

fn storeRow_u0028_u1_u003b_vu4_u003b(row: ptr<function, u32>, data: ptr<function, vec4<u32>>) {
    var i: u32;

    i = 0u;
    loop {
        let _e54 = i;
        if (_e54 < 4u) {
            let _e56 = (*row);
            let _e58 = i;
            let _e60 = i;
            let _e62 = (*data)[_e60];
            atomicStore((&unnamed_1.words[((4u * _e56) + _e58)]), _e62);
            continue;
        } else {
            break;
        }
        continuing {
            let _e65 = i;
            i = (_e65 + bitcast<u32>(1i));
        }
    }
    return;
}

fn panelCount_u0028_() -> u32 {
    let _e53 = unnamed.counts[3u];
    return min(_e53, 8u);
}

fn proposal_u0028_u1_u003b(slot_1: ptr<function, u32>) -> u32 {
    let _e52 = (*slot_1);
    return (28u + (2u * _e52));
}

fn main_1() {
    var p_4: u32;
    var slots: u32;
    var param_3: u32;
    var i_1: u32;
    var at: u32;
    var param_4: u32;
    var param_5: vec4<u32>;
    var param_6: u32;
    var param_7: vec4<u32>;
    var param_8: u32;
    var param_9: vec4<u32>;
    var at_1: u32;
    var param_10: u32;
    var flags: u32;
    var logical_1: vec3<i32>;
    var param_11: u32;
    var z: i32;
    var y: i32;
    var x: i32;
    var neighbour: vec3<i32>;
    var param_12: vec3<i32>;
    var other: u32;
    var param_13: vec3<u32>;
    var param_14: u32;
    var param_15: u32;
    var reset: bool;
    var param_16: u32;
    var i_2: u32;
    var i_3: u32;
    var i_4: u32;
    var local_2: vec3<f32>;
    var phi_500_: bool;
    var phi_653_: bool;
    var phi_671_: bool;
    var phi_672_: bool;

    let _e83 = gl_GlobalInvocationID_1[0u];
    p_4 = _e83;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e89 = p_4;
    let _e90 = slots;
    let _e91 = (_e89 >= _e90);
    phi_500_ = _e91;
    if !(_e91) {
        let _e93 = slots;
        param_3 = _e93;
        let _e94 = proposal_u0028_u1_u003b((&param_3));
        phi_500_ = (_e94 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.words)))) / 4u));
    }
    let _e102 = phi_500_;
    if _e102 {
        return;
    }
    let _e103 = p_4;
    if (_e103 == 0u) {
        let _e105 = panelCount_u0028_();
        atomicStore((&unnamed_1.words[12i]), _e105);
        i_1 = 0u;
        loop {
            let _e108 = i_1;
            let _e109 = panelCount_u0028_();
            if (_e108 < _e109) {
                let _e111 = i_1;
                at = (4u + (3u * _e111));
                let _e114 = i_1;
                let _e118 = unnamed.panels[_e114].center;
                let _e120 = at;
                param_4 = _e120;
                param_5 = bitcast<vec4<u32>>(_e118);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_4), (&param_5));
                let _e121 = at;
                let _e123 = i_1;
                let _e127 = unnamed.panels[_e123].u;
                param_6 = (_e121 + 1u);
                param_7 = bitcast<vec4<u32>>(_e127);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_6), (&param_7));
                let _e129 = at;
                let _e131 = i_1;
                let _e135 = unnamed.panels[_e131].v;
                param_8 = (_e129 + 2u);
                param_9 = bitcast<vec4<u32>>(_e135);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_8), (&param_9));
                continue;
            } else {
                break;
            }
            continuing {
                let _e137 = i_1;
                i_1 = (_e137 + bitcast<u32>(1i));
            }
        }
    }
    let _e140 = p_4;
    param_10 = _e140;
    let _e141 = proposal_u0028_u1_u003b((&param_10));
    at_1 = _e141;
    let _e142 = at_1;
    let _e147 = atomicLoad((&unnamed_1.words[((4u * _e142) + 3u)]));
    flags = _e147;
    let _e148 = flags;
    if (_e148 != 0u) {
        let _e150 = p_4;
        param_11 = _e150;
        let _e151 = logicalCoord_u0028_u1_u003b((&param_11));
        logical_1 = _e151;
        z = -1i;
        loop {
            let _e152 = z;
            if (_e152 <= 1i) {
                y = -1i;
                loop {
                    let _e154 = y;
                    if (_e154 <= 1i) {
                        x = -1i;
                        loop {
                            let _e156 = x;
                            if (_e156 <= 1i) {
                                let _e158 = logical_1;
                                let _e159 = x;
                                let _e160 = y;
                                let _e161 = z;
                                neighbour = (_e158 + vec3<i32>(_e159, _e160, _e161));
                                let _e164 = neighbour;
                                param_12 = _e164;
                                let _e165 = inGrid_u0028_vi3_u003b((&param_12));
                                if !(_e165) {
                                    continue;
                                }
                                let _e167 = neighbour;
                                let _e169 = p_4;
                                let _e170 = levelSize_u0028_();
                                param_13 = bitcast<vec3<u32>>(_e167);
                                param_14 = (_e169 / _e170);
                                let _e172 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_13), (&param_14));
                                other = _e172;
                                let _e173 = other;
                                let _e174 = slots;
                                let _e176 = other;
                                let _e177 = p_4;
                                if ((_e173 < _e174) && (_e176 != _e177)) {
                                    let _e180 = other;
                                    param_15 = _e180;
                                    let _e181 = proposal_u0028_u1_u003b((&param_15));
                                    let _e186 = atomicOr((&unnamed_1.words[(4u * (_e181 + 1u))]), 1u);
                                }
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e187 = x;
                                x = (_e187 + 1i);
                            }
                        }
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e189 = y;
                        y = (_e189 + 1i);
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e191 = z;
                z = (_e191 + 1i);
            }
        }
    }
    let _e193 = flags;
    let _e195 = ((_e193 & 1u) != 0u);
    phi_653_ = _e195;
    if !(_e195) {
        let _e199 = unnamed.frame[0u];
        phi_653_ = (_e199 == 0u);
    }
    let _e202 = phi_653_;
    reset = _e202;
    let _e203 = reset;
    phi_672_ = _e203;
    if !(_e203) {
        let _e205 = p_4;
        let _e210 = (_e205 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
        phi_671_ = _e210;
        if _e210 {
            let _e211 = p_4;
            let _e214 = unnamed.plan[_e211];
            phi_671_ = ((_e214 & 2147483648u) != 0u);
        }
        let _e218 = phi_671_;
        phi_672_ = _e218;
    }
    let _e220 = phi_672_;
    reset = _e220;
    let _e221 = reset;
    if !(_e221) {
        let _e223 = p_4;
        param_16 = _e223;
        applySchedule_u0028_u1_u003b((&param_16));
    }
    let _e224 = reset;
    if !(_e224) {
        return;
    }
    let _e226 = p_4;
    if (_e226 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.probes))))) {
        return;
    }
    i_2 = 0u;
    loop {
        let _e232 = i_2;
        if (_e232 < 16u) {
            let _e234 = p_4;
            let _e235 = i_2;
            unnamed_2.probes[_e234].mass[_e235] = vec4<f32>(0f, 0f, 0f, 0f);
            let _e240 = p_4;
            let _e241 = i_2;
            unnamed_2.probes[_e240].ordinal[_e241] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e246 = i_2;
            i_2 = (_e246 + bitcast<u32>(1i));
        }
    }
    i_3 = 0u;
    loop {
        let _e249 = i_3;
        if (_e249 < 216u) {
            let _e251 = p_4;
            let _e252 = i_3;
            unnamed_2.probes[_e251].history[_e252] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e257 = i_3;
            i_3 = (_e257 + bitcast<u32>(1i));
        }
    }
    let _e260 = p_4;
    unnamed_2.probes[_e260].signal = vec4<f32>(0f, 0f, 0f, 0f);
    let _e264 = p_4;
    unnamed_2.probes[_e264].schedule = vec4<f32>(0f, 0f, 0f, 0f);
    i_4 = 0u;
    loop {
        let _e268 = i_4;
        if (_e268 < 320u) {
            let _e270 = p_4;
            let _e272 = i_4;
            unnamed_3.atlas[((_e270 * 321u) + _e272)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e276 = i_4;
            i_4 = (_e276 + bitcast<u32>(1i));
        }
    }
    let _e279 = p_4;
    let _e282 = flags;
    if ((_e282 & 1u) != 0u) {
        let _e285 = at_1;
        let _e289 = atomicLoad((&unnamed_1.words[(4u * _e285)]));
        let _e290 = at_1;
        let _e295 = atomicLoad((&unnamed_1.words[((4u * _e290) + 1u)]));
        let _e296 = at_1;
        let _e301 = atomicLoad((&unnamed_1.words[((4u * _e296) + 2u)]));
        local_2 = bitcast<vec3<f32>>(vec3<u32>(_e289, _e295, _e301));
    } else {
        local_2 = vec3<f32>(0f, 0f, 0f);
    }
    let _e304 = local_2;
    unnamed_3.atlas[((_e279 * 321u) + 320u)] = vec4<f32>(_e304.x, _e304.y, _e304.z, 0f);
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
