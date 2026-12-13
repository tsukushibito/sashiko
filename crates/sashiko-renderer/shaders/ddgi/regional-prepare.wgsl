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

struct History {
    atlas: array<vec4<f32>>,
}

struct Selection {
    keys: array<vec2<u32>>,
}

@group(0) @binding(0)
var<storage> unnamed: Frame;
@group(0) @binding(2)
var<storage> unnamed_1: RegionalState;
var<private> gl_GlobalInvocationID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
@group(0) @binding(3)
var<storage, read_write> unnamed_3: Selection;
var<workgroup> ddgiDecision: u32;

fn gridSize_u0028_() -> vec3<u32> {
    let _e40 = unnamed.counts;
    return clamp(_e40.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e40 = gridSize_u0028_();
    s = _e40;
    let _e42 = s[0u];
    let _e44 = s[1u];
    let _e47 = s[2u];
    return ((_e42 * _e44) * _e47);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local: vec4<u32>;

    let _e41 = (*level);
    if (_e41 == 0u) {
        let _e44 = unnamed.nearRing;
        local = _e44;
    } else {
        let _e46 = unnamed.farRing;
        local = _e46;
    }
    let _e47 = local;
    let _e49 = gridSize_u0028_();
    return (_e47.xyz % _e49);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p: vec3<u32>;
    var param: u32;

    let _e44 = gridSize_u0028_();
    s_1 = _e44;
    let _e47 = unnamed.frame[3u];
    if (_e47 == 0u) {
        let _e50 = (*logical)[0u];
        let _e52 = s_1[0u];
        let _e54 = (*logical)[1u];
        let _e56 = s_1[1u];
        let _e58 = (*logical)[2u];
        return (_e50 + (_e52 * (_e54 + (_e56 * _e58))));
    }
    let _e63 = (*logical);
    let _e64 = (*level_1);
    param = _e64;
    let _e65 = ring_u0028_u1_u003b((&param));
    let _e67 = s_1;
    p = ((_e63 + _e65) % _e67);
    let _e69 = (*level_1);
    let _e70 = levelSize_u0028_();
    let _e73 = p[0u];
    let _e76 = s_1[0u];
    let _e78 = p[1u];
    let _e80 = s_1[1u];
    let _e82 = p[2u];
    return (((_e69 * _e70) + _e73) + (_e76 * (_e78 + (_e80 * _e82))));
}

fn regionCorner_u0028_u1_u003b_vu3_u003b(c: ptr<function, u32>, dims: ptr<function, vec3<u32>>) -> vec3<u32> {
    let _e41 = (*c);
    let _e43 = (*dims)[0u];
    let _e45 = (*c);
    let _e47 = (*dims)[0u];
    let _e50 = (*dims)[1u];
    let _e52 = (*c);
    let _e54 = (*dims)[0u];
    let _e56 = (*dims)[1u];
    return (vec3(4u) * vec3<u32>((_e41 % _e43), ((_e45 / _e47) % _e50), (_e52 / (_e54 * _e56))));
}

fn cellVote_u0028_u1_u003b_u1_u003b_u1_u003b(c_1: ptr<function, u32>, level_2: ptr<function, u32>, n: ptr<function, u32>) -> u32 {
    var dims_1: vec3<u32>;
    var corner: vec3<u32>;
    var param_1: u32;
    var param_2: vec3<u32>;
    var sum: f32;
    var count: u32;
    var i: u32;
    var xyz: vec3<u32>;
    var p_1: u32;
    var param_3: vec3<u32>;
    var param_4: u32;
    var phi_301_: bool;
    var phi_309_: bool;
    var phi_322_: bool;

    let _e53 = gridSize_u0028_();
    dims_1 = ((_e53 + vec3(3u)) / vec3(4u));
    let _e58 = (*c_1);
    let _e60 = dims_1[0u];
    let _e62 = dims_1[1u];
    let _e65 = dims_1[2u];
    if (_e58 >= ((_e60 * _e62) * _e65)) {
        return 0u;
    }
    let _e68 = (*c_1);
    param_1 = _e68;
    let _e69 = dims_1;
    param_2 = _e69;
    let _e70 = regionCorner_u0028_u1_u003b_vu3_u003b((&param_1), (&param_2));
    corner = _e70;
    sum = 0f;
    count = 0u;
    i = 0u;
    loop {
        let _e71 = i;
        if (_e71 < 64u) {
            let _e73 = corner;
            let _e74 = i;
            let _e76 = i;
            let _e79 = i;
            xyz = (_e73 + vec3<u32>((_e74 % 4u), ((_e76 / 4u) % 4u), (_e79 / 16u)));
            let _e83 = xyz;
            let _e84 = gridSize_u0028_();
            if any((_e83 >= _e84)) {
                continue;
            }
            let _e87 = xyz;
            param_3 = _e87;
            let _e88 = (*level_2);
            param_4 = _e88;
            let _e89 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_3), (&param_4));
            p_1 = _e89;
            let _e90 = p_1;
            let _e91 = (*n);
            let _e93 = (*level_2);
            let _e94 = ((_e90 / _e91) != _e93);
            phi_301_ = _e94;
            if !(_e94) {
                let _e96 = p_1;
                let _e99 = unnamed.plan[_e96];
                phi_301_ = ((_e99 & 2147483648u) != 0u);
            }
            let _e103 = phi_301_;
            phi_309_ = _e103;
            if !(_e103) {
                let _e105 = p_1;
                let _e110 = unnamed_1.probes[_e105].signal[1u];
                phi_309_ = (_e110 != 1f);
            }
            let _e113 = phi_309_;
            phi_322_ = _e113;
            if !(_e113) {
                let _e115 = p_1;
                let _e120 = unnamed_1.probes[_e115].schedule[2u];
                let _e124 = unnamed.frame[0u];
                phi_322_ = (bitcast<u32>(_e120) != (_e124 - 1u));
            }
            let _e128 = phi_322_;
            if _e128 {
                continue;
            }
            let _e129 = p_1;
            let _e134 = unnamed_1.probes[_e129].signal[0u];
            let _e135 = sum;
            sum = (_e135 + _e134);
            let _e137 = count;
            count = (_e137 + bitcast<u32>(1i));
            continue;
        } else {
            break;
        }
        continuing {
            let _e140 = i;
            i = (_e140 + bitcast<u32>(1i));
        }
    }
    let _e143 = count;
    if (_e143 < 8u) {
        return 0u;
    }
    let _e145 = sum;
    let _e147 = count;
    if (abs(_e145) < (0.22f * f32(_e147))) {
        return 4u;
    }
    let _e151 = sum;
    return (4u | select(16u, 8u, (_e151 > 0f)));
}

fn requestFlags_u0028_u1_u003b(p_2: ptr<function, u32>) -> u32 {
    var eligible: bool;
    var phi_165_: bool;
    var phi_187_: bool;

    let _e41 = (*p_2);
    let _e44 = unnamed.plan[_e41];
    let _e45 = (_e44 > 0u);
    phi_165_ = _e45;
    if _e45 {
        let _e46 = (*p_2);
        let _e49 = unnamed.plan[_e46];
        phi_165_ = ((_e49 & 2147483648u) == 0u);
    }
    let _e53 = phi_165_;
    phi_187_ = _e53;
    if _e53 {
        let _e54 = (*p_2);
        let _e59 = unnamed_1.probes[_e54].signal[1u];
        phi_187_ = (_e59 == 1f);
    }
    let _e62 = phi_187_;
    eligible = _e62;
    let _e63 = eligible;
    if !(_e63) {
        return 0u;
    }
    let _e65 = (*p_2);
    let _e70 = unnamed_1.probes[_e65].signal[2u];
    return (1u | select(0u, 2u, (_e70 > 0f)));
}

fn main_1() {
    var p_3: u32;
    var n_1: u32;
    var level_3: u32;
    var flags: u32;
    var param_5: u32;
    var param_6: u32;
    var param_7: u32;
    var param_8: u32;
    var i_1: u32;
    var phi_382_: bool;
    var phi_405_: bool;
    var phi_417_: bool;
    var phi_431_: bool;
    var phi_449_: bool;
    var phi_484_: bool;

    let _e49 = gl_GlobalInvocationID_1[0u];
    p_3 = _e49;
    let _e50 = p_3;
    let _e56 = (_e50 >= (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u));
    phi_382_ = _e56;
    if !(_e56) {
        let _e58 = p_3;
        phi_382_ = (_e58 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e65 = phi_382_;
    if _e65 {
        return;
    }
    let _e66 = levelSize_u0028_();
    n_1 = _e66;
    let _e67 = p_3;
    let _e68 = n_1;
    level_3 = (_e67 / _e68);
    let _e70 = level_3;
    let _e71 = (_e70 >= 2u);
    phi_405_ = _e71;
    if !(_e71) {
        let _e73 = level_3;
        let _e75 = n_1;
        phi_405_ = (((_e73 + 1u) * _e75) > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.probes)))));
    }
    let _e83 = phi_405_;
    phi_417_ = _e83;
    if !(_e83) {
        let _e85 = level_3;
        let _e87 = n_1;
        phi_417_ = (((_e85 + 1u) * _e87) > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e95 = phi_417_;
    phi_431_ = _e95;
    if !(_e95) {
        let _e97 = p_3;
        phi_431_ = (_e97 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.keys)))));
    }
    let _e104 = phi_431_;
    if _e104 {
        return;
    }
    let _e105 = p_3;
    param_5 = _e105;
    let _e106 = requestFlags_u0028_u1_u003b((&param_5));
    flags = _e106;
    let _e107 = flags;
    let _e109 = ((_e107 & 1u) != 0u);
    phi_449_ = _e109;
    if _e109 {
        let _e110 = p_3;
        let _e115 = unnamed_1.probes[_e110].schedule[3u];
        phi_449_ = (_e115 >= 180f);
    }
    let _e118 = phi_449_;
    if _e118 {
        let _e119 = flags;
        flags = (_e119 | 32u);
    }
    let _e121 = p_3;
    let _e122 = flags;
    let _e123 = p_3;
    let _e124 = n_1;
    param_6 = (_e123 % _e124);
    let _e126 = level_3;
    param_7 = _e126;
    let _e127 = n_1;
    param_8 = _e127;
    let _e128 = cellVote_u0028_u1_u003b_u1_u003b_u1_u003b((&param_6), (&param_7), (&param_8));
    let _e130 = p_3;
    let _e135 = unnamed_1.probes[_e130].signal[3u];
    unnamed_3.keys[_e121] = vec2<u32>((_e122 | _e128), bitcast<u32>(_e135));
    let _e142 = unnamed.frame[0u];
    let _e143 = (_e142 != 0u);
    phi_484_ = _e143;
    if _e143 {
        let _e144 = p_3;
        let _e147 = unnamed.plan[_e144];
        phi_484_ = ((_e147 & 2147483648u) == 0u);
    }
    let _e151 = phi_484_;
    if _e151 {
        return;
    }
    i_1 = 0u;
    loop {
        let _e152 = i_1;
        if (_e152 < 321u) {
            let _e154 = p_3;
            let _e156 = i_1;
            unnamed_2.atlas[((_e154 * 321u) + _e156)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e160 = i_1;
            i_1 = (_e160 + bitcast<u32>(1i));
        }
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
