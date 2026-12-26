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

    let _e50 = (*level);
    if (_e50 == 0u) {
        let _e54 = unnamed.nearRing[3u];
        local = _e54;
    } else {
        let _e57 = unnamed.farRing[3u];
        local = _e57;
    }
    let _e58 = local;
    return (_e58 != 0u);
}

fn requestFlags_u0028_u1_u003b(p: ptr<function, u32>) -> u32 {
    var eligible: bool;
    var phi_285_: bool;
    var phi_307_: bool;

    let _e50 = (*p);
    let _e53 = unnamed.plan[_e50];
    let _e54 = (_e53 > 0u);
    phi_285_ = _e54;
    if _e54 {
        let _e55 = (*p);
        let _e58 = unnamed.plan[_e55];
        phi_285_ = ((_e58 & 2147483648u) == 0u);
    }
    let _e62 = phi_285_;
    phi_307_ = _e62;
    if _e62 {
        let _e63 = (*p);
        let _e68 = unnamed_2.probes[_e63].signal[1u];
        phi_307_ = (_e68 == 1f);
    }
    let _e71 = phi_307_;
    eligible = _e71;
    let _e72 = eligible;
    if !(_e72) {
        return 0u;
    }
    let _e74 = (*p);
    let _e79 = unnamed_2.probes[_e74].signal[2u];
    return (1u | select(0u, 2u, (_e79 > 0f)));
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e49 = unnamed.counts;
    return clamp(_e49.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e49 = gridSize_u0028_();
    s = _e49;
    let _e51 = s[0u];
    let _e53 = s[1u];
    let _e56 = s[2u];
    return ((_e51 * _e53) * _e56);
}

fn applySchedule_u0028_u1_u003b(p_1: ptr<function, u32>) {
    var n: u32;
    var level_1: u32;
    var clock: vec4<u32>;
    var elapsed: f32;
    var mask: u32;
    var last: u32;
    var grant: bool;
    var param: u32;
    var phase: u32;
    var since: u32;
    var pastPhase: u32;
    var broad: bool;
    var status: f32;
    var count: f32;
    var param_1: u32;
    var quiet: bool;
    var light: bool;
    var local_1: f32;
    var phi_338_: bool;
    var phi_347_: bool;
    var phi_397_: bool;
    var phi_398_: bool;
    var phi_399_: bool;
    var phi_462_: bool;
    var phi_480_: bool;
    var phi_481_: bool;
    var phi_496_: bool;
    var phi_505_: bool;
    var phi_524_: bool;
    var phi_525_: bool;

    let _e67 = levelSize_u0028_();
    n = _e67;
    let _e68 = (*p_1);
    let _e69 = n;
    level_1 = (_e68 / _e69);
    let _e71 = level_1;
    let _e72 = (_e71 >= 2u);
    phi_338_ = _e72;
    if !(_e72) {
        let _e74 = (*p_1);
        phi_338_ = (_e74 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e81 = phi_338_;
    phi_347_ = _e81;
    if !(_e81) {
        let _e83 = (*p_1);
        phi_347_ = (_e83 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.probes)))));
    }
    let _e90 = phi_347_;
    if _e90 {
        return;
    }
    let _e91 = level_1;
    let _e94 = unnamed_2.clockState[_e91];
    clock = _e94;
    let _e96 = clock[0u];
    elapsed = bitcast<f32>(_e96);
    let _e98 = elapsed;
    mask = select(2u, 1u, (_e98 < 1f));
    let _e101 = (*p_1);
    let _e106 = unnamed_2.probes[_e101].signal[3u];
    last = bitcast<u32>(_e106);
    let _e108 = (*p_1);
    param = _e108;
    let _e109 = requestFlags_u0028_u1_u003b((&param));
    let _e110 = mask;
    let _e112 = ((_e109 & _e110) != 0u);
    phi_399_ = _e112;
    if _e112 {
        let _e113 = last;
        let _e115 = clock[2u];
        let _e116 = (_e113 < _e115);
        phi_398_ = _e116;
        if !(_e116) {
            let _e118 = last;
            let _e120 = clock[2u];
            let _e121 = (_e118 == _e120);
            phi_397_ = _e121;
            if _e121 {
                let _e122 = (*p_1);
                let _e123 = n;
                let _e126 = clock[3u];
                phi_397_ = ((_e122 % _e123) < _e126);
            }
            let _e129 = phi_397_;
            phi_398_ = _e129;
        }
        let _e131 = phi_398_;
        phi_399_ = _e131;
    }
    let _e133 = phi_399_;
    grant = _e133;
    let _e134 = (*p_1);
    let _e135 = (*p_1);
    let _e139 = (*p_1);
    phase = (((_e134 ^ (_e135 >> bitcast<u32>(3u))) ^ (_e139 >> bitcast<u32>(7u))) % 6u);
    let _e146 = unnamed.frame[0u];
    let _e147 = (*p_1);
    let _e152 = unnamed_2.probes[_e147].schedule[2u];
    since = (_e146 - bitcast<u32>(_e152));
    let _e157 = unnamed.frame[0u];
    let _e160 = phase;
    pastPhase = ((((_e157 % 6u) + 6u) - _e160) % 6u);
    let _e163 = elapsed;
    broad = (_e163 < 2f);
    let _e165 = (*p_1);
    let _e171 = unnamed_3.atlas[((_e165 * 321u) + 320u)][3u];
    status = _e171;
    let _e172 = grant;
    count = select(56f, 112f, _e172);
    let _e174 = level_1;
    param_1 = _e174;
    let _e175 = staggerUpdates_u0028_u1_u003b((&param_1));
    let _e176 = status;
    let _e178 = (_e175 && (_e176 != 0f));
    phi_462_ = _e178;
    if _e178 {
        let _e179 = (*p_1);
        let _e184 = unnamed_2.probes[_e179].schedule[3u];
        phi_462_ = (_e184 >= 180f);
    }
    let _e187 = phi_462_;
    let _e188 = since;
    let _e191 = since;
    let _e192 = pastPhase;
    let _e194 = ((_e187 && (_e188 > 0u)) && (_e191 <= _e192));
    phi_481_ = _e194;
    if _e194 {
        let _e195 = broad;
        phi_480_ = _e195;
        if !(_e195) {
            let _e197 = (*p_1);
            let _e202 = unnamed_2.probes[_e197].signal[2u];
            phi_480_ = (_e202 == 0f);
        }
        let _e205 = phi_480_;
        phi_481_ = _e205;
    }
    let _e207 = phi_481_;
    if _e207 {
        let _e208 = elapsed;
        let _e210 = grant;
        let _e212 = ((_e208 >= 1f) && !(_e210));
        phi_496_ = _e212;
        if _e212 {
            let _e213 = (*p_1);
            let _e218 = unnamed_2.probes[_e213].signal[2u];
            phi_496_ = (_e218 == 0f);
        }
        let _e221 = phi_496_;
        phi_505_ = _e221;
        if _e221 {
            let _e222 = (*p_1);
            let _e227 = unnamed_2.probes[_e222].signal[0u];
            phi_505_ = (abs(_e227) < 0.22f);
        }
        let _e231 = phi_505_;
        quiet = _e231;
        let _e232 = broad;
        let _e233 = status;
        let _e235 = (_e232 && (_e233 > 0f));
        phi_525_ = _e235;
        if _e235 {
            let _e236 = quiet;
            let _e238 = since;
            let _e240 = (!(_e236) || (_e238 >= 2u));
            phi_524_ = _e240;
            if !(_e240) {
                let _e242 = pastPhase;
                phi_524_ = ((_e242 & 1u) == 0u);
            }
            let _e246 = phi_524_;
            phi_525_ = _e246;
        }
        let _e248 = phi_525_;
        light = _e248;
        let _e249 = light;
        if _e249 {
            let _e250 = count;
            local_1 = -(_e250);
        } else {
            local_1 = -1f;
        }
        let _e252 = local_1;
        count = _e252;
    }
    let _e253 = (*p_1);
    let _e254 = count;
    let _e256 = clock[1u];
    let _e258 = vec2<f32>(_e254, bitcast<f32>(_e256));
    unnamed_2.probes[_e253].schedule[0u] = _e258.x;
    unnamed_2.probes[_e253].schedule[1u] = _e258.y;
    let _e269 = grant;
    if _e269 {
        let _e270 = (*p_1);
        let _e273 = unnamed.frame[0u];
        unnamed_2.probes[_e270].signal[3u] = bitcast<f32>((_e273 + 1u));
    }
    return;
}

fn ring_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec3<u32> {
    var local_2: vec4<u32>;

    let _e50 = (*level_2);
    if (_e50 == 0u) {
        let _e53 = unnamed.nearRing;
        local_2 = _e53;
    } else {
        let _e55 = unnamed.farRing;
        local_2 = _e55;
    }
    let _e56 = local_2;
    let _e58 = gridSize_u0028_();
    return (_e56.xyz % _e58);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_3: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p_2: vec3<u32>;
    var param_2: u32;

    let _e53 = gridSize_u0028_();
    s_1 = _e53;
    let _e56 = unnamed.frame[3u];
    if (_e56 == 0u) {
        let _e59 = (*logical)[0u];
        let _e61 = s_1[0u];
        let _e63 = (*logical)[1u];
        let _e65 = s_1[1u];
        let _e67 = (*logical)[2u];
        return (_e59 + (_e61 * (_e63 + (_e65 * _e67))));
    }
    let _e72 = (*logical);
    let _e73 = (*level_3);
    param_2 = _e73;
    let _e74 = ring_u0028_u1_u003b((&param_2));
    let _e76 = s_1;
    p_2 = ((_e72 + _e74) % _e76);
    let _e78 = (*level_3);
    let _e79 = levelSize_u0028_();
    let _e82 = p_2[0u];
    let _e85 = s_1[0u];
    let _e87 = p_2[1u];
    let _e89 = s_1[1u];
    let _e91 = p_2[2u];
    return (((_e78 * _e79) + _e82) + (_e85 * (_e87 + (_e89 * _e91))));
}

fn inGrid_u0028_vi3_u003b(p_3: ptr<function, vec3<i32>>) -> bool {
    var phi_229_: bool;

    let _e49 = (*p_3);
    let _e51 = all((_e49 >= vec3<i32>(0i, 0i, 0i)));
    phi_229_ = _e51;
    if _e51 {
        let _e52 = (*p_3);
        let _e53 = gridSize_u0028_();
        phi_229_ = all((_e52 < bitcast<vec3<i32>>(_e53)));
    }
    let _e58 = phi_229_;
    return _e58;
}

fn logicalCoord_u0028_u1_u003b(slot: ptr<function, u32>) -> vec3<i32> {
    var s_2: vec3<u32>;
    var p_4: vec3<u32>;
    var param_3: u32;

    let _e52 = gridSize_u0028_();
    s_2 = _e52;
    let _e53 = (*slot);
    let _e55 = s_2[0u];
    let _e57 = (*slot);
    let _e59 = s_2[0u];
    let _e62 = s_2[1u];
    let _e64 = (*slot);
    let _e66 = s_2[0u];
    let _e68 = s_2[1u];
    let _e72 = s_2[2u];
    p_4 = vec3<u32>((_e53 % _e55), ((_e57 / _e59) % _e62), ((_e64 / (_e66 * _e68)) % _e72));
    let _e75 = p_4;
    let _e76 = s_2;
    let _e78 = (*slot);
    let _e79 = levelSize_u0028_();
    param_3 = (_e78 / _e79);
    let _e81 = ring_u0028_u1_u003b((&param_3));
    let _e83 = s_2;
    return bitcast<vec3<i32>>((((_e75 + _e76) - _e81) % _e83));
}

fn storeRow_u0028_u1_u003b_vu4_u003b(row: ptr<function, u32>, data: ptr<function, vec4<u32>>) {
    var i: u32;

    i = 0u;
    loop {
        let _e51 = i;
        if (_e51 < 4u) {
            let _e53 = (*row);
            let _e55 = i;
            let _e57 = i;
            let _e59 = (*data)[_e57];
            atomicStore((&unnamed_1.words[((4u * _e53) + _e55)]), _e59);
            continue;
        } else {
            break;
        }
        continuing {
            let _e62 = i;
            i = (_e62 + bitcast<u32>(1i));
        }
    }
    return;
}

fn panelCount_u0028_() -> u32 {
    let _e50 = unnamed.counts[3u];
    return min(_e50, 8u);
}

fn proposal_u0028_u1_u003b(slot_1: ptr<function, u32>) -> u32 {
    let _e49 = (*slot_1);
    return (28u + (2u * _e49));
}

fn main_1() {
    var p_5: u32;
    var slots: u32;
    var param_4: u32;
    var i_1: u32;
    var at: u32;
    var param_5: u32;
    var param_6: vec4<u32>;
    var param_7: u32;
    var param_8: vec4<u32>;
    var param_9: u32;
    var param_10: vec4<u32>;
    var at_1: u32;
    var param_11: u32;
    var flags: u32;
    var logical_1: vec3<i32>;
    var param_12: u32;
    var z: i32;
    var y: i32;
    var x: i32;
    var neighbour: vec3<i32>;
    var param_13: vec3<i32>;
    var other: u32;
    var param_14: vec3<u32>;
    var param_15: u32;
    var param_16: u32;
    var reset: bool;
    var param_17: u32;
    var i_2: u32;
    var i_3: u32;
    var i_4: u32;
    var local_3: vec3<f32>;
    var phi_580_: bool;
    var phi_732_: bool;
    var phi_749_: bool;
    var phi_750_: bool;

    let _e80 = gl_GlobalInvocationID_1[0u];
    p_5 = _e80;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.atlas)))) / 321u);
    let _e86 = p_5;
    let _e87 = slots;
    let _e88 = (_e86 >= _e87);
    phi_580_ = _e88;
    if !(_e88) {
        let _e90 = slots;
        param_4 = _e90;
        let _e91 = proposal_u0028_u1_u003b((&param_4));
        phi_580_ = (_e91 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.words)))) / 4u));
    }
    let _e99 = phi_580_;
    if _e99 {
        return;
    }
    let _e100 = p_5;
    if (_e100 == 0u) {
        let _e102 = panelCount_u0028_();
        atomicStore((&unnamed_1.words[12i]), _e102);
        i_1 = 0u;
        loop {
            let _e105 = i_1;
            let _e106 = panelCount_u0028_();
            if (_e105 < _e106) {
                let _e108 = i_1;
                at = (4u + (3u * _e108));
                let _e111 = i_1;
                let _e115 = unnamed.panels[_e111].center;
                let _e117 = at;
                param_5 = _e117;
                param_6 = bitcast<vec4<u32>>(_e115);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_5), (&param_6));
                let _e118 = at;
                let _e120 = i_1;
                let _e124 = unnamed.panels[_e120].u;
                param_7 = (_e118 + 1u);
                param_8 = bitcast<vec4<u32>>(_e124);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_7), (&param_8));
                let _e126 = at;
                let _e128 = i_1;
                let _e132 = unnamed.panels[_e128].v;
                param_9 = (_e126 + 2u);
                param_10 = bitcast<vec4<u32>>(_e132);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_9), (&param_10));
                continue;
            } else {
                break;
            }
            continuing {
                let _e134 = i_1;
                i_1 = (_e134 + bitcast<u32>(1i));
            }
        }
    }
    let _e137 = p_5;
    param_11 = _e137;
    let _e138 = proposal_u0028_u1_u003b((&param_11));
    at_1 = _e138;
    let _e139 = at_1;
    let _e144 = atomicLoad((&unnamed_1.words[((4u * _e139) + 3u)]));
    flags = _e144;
    let _e145 = flags;
    if (_e145 != 0u) {
        let _e147 = p_5;
        param_12 = _e147;
        let _e148 = logicalCoord_u0028_u1_u003b((&param_12));
        logical_1 = _e148;
        z = -1i;
        loop {
            let _e149 = z;
            if (_e149 <= 1i) {
                y = -1i;
                loop {
                    let _e151 = y;
                    if (_e151 <= 1i) {
                        x = -1i;
                        loop {
                            let _e153 = x;
                            if (_e153 <= 1i) {
                                let _e155 = logical_1;
                                let _e156 = x;
                                let _e157 = y;
                                let _e158 = z;
                                neighbour = (_e155 + vec3<i32>(_e156, _e157, _e158));
                                let _e161 = neighbour;
                                param_13 = _e161;
                                let _e162 = inGrid_u0028_vi3_u003b((&param_13));
                                if !(_e162) {
                                    continue;
                                }
                                let _e164 = neighbour;
                                let _e166 = p_5;
                                let _e167 = levelSize_u0028_();
                                param_14 = bitcast<vec3<u32>>(_e164);
                                param_15 = (_e166 / _e167);
                                let _e169 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_14), (&param_15));
                                other = _e169;
                                let _e170 = other;
                                let _e171 = slots;
                                let _e173 = other;
                                let _e174 = p_5;
                                if ((_e170 < _e171) && (_e173 != _e174)) {
                                    let _e177 = other;
                                    param_16 = _e177;
                                    let _e178 = proposal_u0028_u1_u003b((&param_16));
                                    let _e183 = atomicOr((&unnamed_1.words[(4u * (_e178 + 1u))]), 1u);
                                }
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e184 = x;
                                x = (_e184 + 1i);
                            }
                        }
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e186 = y;
                        y = (_e186 + 1i);
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e188 = z;
                z = (_e188 + 1i);
            }
        }
    }
    let _e190 = flags;
    let _e192 = ((_e190 & 1u) != 0u);
    phi_732_ = _e192;
    if !(_e192) {
        let _e196 = unnamed.frame[0u];
        phi_732_ = (_e196 == 0u);
    }
    let _e199 = phi_732_;
    reset = _e199;
    let _e200 = reset;
    phi_750_ = _e200;
    if !(_e200) {
        let _e202 = p_5;
        let _e207 = (_e202 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
        phi_749_ = _e207;
        if _e207 {
            let _e208 = p_5;
            let _e211 = unnamed.plan[_e208];
            phi_749_ = ((_e211 & 2147483648u) != 0u);
        }
        let _e215 = phi_749_;
        phi_750_ = _e215;
    }
    let _e217 = phi_750_;
    reset = _e217;
    let _e218 = reset;
    if !(_e218) {
        let _e220 = p_5;
        param_17 = _e220;
        applySchedule_u0028_u1_u003b((&param_17));
    }
    let _e221 = reset;
    if !(_e221) {
        return;
    }
    let _e223 = p_5;
    if (_e223 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.probes))))) {
        return;
    }
    i_2 = 0u;
    loop {
        let _e229 = i_2;
        if (_e229 < 16u) {
            let _e231 = p_5;
            let _e232 = i_2;
            unnamed_2.probes[_e231].mass[_e232] = vec4<f32>(0f, 0f, 0f, 0f);
            let _e237 = p_5;
            let _e238 = i_2;
            unnamed_2.probes[_e237].ordinal[_e238] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e243 = i_2;
            i_2 = (_e243 + bitcast<u32>(1i));
        }
    }
    i_3 = 0u;
    loop {
        let _e246 = i_3;
        if (_e246 < 216u) {
            let _e248 = p_5;
            let _e249 = i_3;
            unnamed_2.probes[_e248].history[_e249] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e254 = i_3;
            i_3 = (_e254 + bitcast<u32>(1i));
        }
    }
    let _e257 = p_5;
    unnamed_2.probes[_e257].signal = vec4<f32>(0f, 0f, 0f, 0f);
    let _e261 = p_5;
    unnamed_2.probes[_e261].schedule = vec4<f32>(0f, 0f, 0f, 0f);
    i_4 = 0u;
    loop {
        let _e265 = i_4;
        if (_e265 < 320u) {
            let _e267 = p_5;
            let _e269 = i_4;
            unnamed_3.atlas[((_e267 * 321u) + _e269)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e273 = i_4;
            i_4 = (_e273 + bitcast<u32>(1i));
        }
    }
    let _e276 = p_5;
    let _e279 = flags;
    if ((_e279 & 1u) != 0u) {
        let _e282 = at_1;
        let _e286 = atomicLoad((&unnamed_1.words[(4u * _e282)]));
        let _e287 = at_1;
        let _e292 = atomicLoad((&unnamed_1.words[((4u * _e287) + 1u)]));
        let _e293 = at_1;
        let _e298 = atomicLoad((&unnamed_1.words[((4u * _e293) + 2u)]));
        local_3 = bitcast<vec3<f32>>(vec3<u32>(_e286, _e292, _e298));
    } else {
        local_3 = vec3<f32>(0f, 0f, 0f);
    }
    let _e301 = local_3;
    unnamed_3.atlas[((_e276 * 321u) + 320u)] = vec4<f32>(_e301.x, _e301.y, _e301.z, 0f);
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
