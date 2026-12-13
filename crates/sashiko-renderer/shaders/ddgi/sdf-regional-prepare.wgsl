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
    let _e41 = unnamed.counts;
    return clamp(_e41.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e41 = gridSize_u0028_();
    s = _e41;
    let _e43 = s[0u];
    let _e45 = s[1u];
    let _e48 = s[2u];
    return ((_e43 * _e45) * _e48);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local: vec4<u32>;

    let _e42 = (*level);
    if (_e42 == 0u) {
        let _e45 = unnamed.nearRing;
        local = _e45;
    } else {
        let _e47 = unnamed.farRing;
        local = _e47;
    }
    let _e48 = local;
    let _e50 = gridSize_u0028_();
    return (_e48.xyz % _e50);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p: vec3<u32>;
    var param: u32;

    let _e45 = gridSize_u0028_();
    s_1 = _e45;
    let _e48 = unnamed.frame[3u];
    if (_e48 == 0u) {
        let _e51 = (*logical)[0u];
        let _e53 = s_1[0u];
        let _e55 = (*logical)[1u];
        let _e57 = s_1[1u];
        let _e59 = (*logical)[2u];
        return (_e51 + (_e53 * (_e55 + (_e57 * _e59))));
    }
    let _e64 = (*logical);
    let _e65 = (*level_1);
    param = _e65;
    let _e66 = ring_u0028_u1_u003b((&param));
    let _e68 = s_1;
    p = ((_e64 + _e66) % _e68);
    let _e70 = (*level_1);
    let _e71 = levelSize_u0028_();
    let _e74 = p[0u];
    let _e77 = s_1[0u];
    let _e79 = p[1u];
    let _e81 = s_1[1u];
    let _e83 = p[2u];
    return (((_e70 * _e71) + _e74) + (_e77 * (_e79 + (_e81 * _e83))));
}

fn regionCorner_u0028_u1_u003b_vu3_u003b(c: ptr<function, u32>, dims: ptr<function, vec3<u32>>) -> vec3<u32> {
    let _e42 = (*c);
    let _e44 = (*dims)[0u];
    let _e46 = (*c);
    let _e48 = (*dims)[0u];
    let _e51 = (*dims)[1u];
    let _e53 = (*c);
    let _e55 = (*dims)[0u];
    let _e57 = (*dims)[1u];
    return (vec3(4u) * vec3<u32>((_e42 % _e44), ((_e46 / _e48) % _e51), (_e53 / (_e55 * _e57))));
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
    var phi_249_: bool;
    var phi_271_: bool;
    var phi_285_: bool;

    let _e54 = gridSize_u0028_();
    dims_1 = ((_e54 + vec3(3u)) / vec3(4u));
    let _e59 = (*c_1);
    let _e61 = dims_1[0u];
    let _e63 = dims_1[1u];
    let _e66 = dims_1[2u];
    if (_e59 >= ((_e61 * _e63) * _e66)) {
        return 0u;
    }
    let _e69 = (*c_1);
    param_1 = _e69;
    let _e70 = dims_1;
    param_2 = _e70;
    let _e71 = regionCorner_u0028_u1_u003b_vu3_u003b((&param_1), (&param_2));
    corner = _e71;
    sum = 0f;
    count = 0u;
    i = 0u;
    loop {
        let _e72 = i;
        if (_e72 < 64u) {
            let _e74 = corner;
            let _e75 = i;
            let _e77 = i;
            let _e80 = i;
            xyz = (_e74 + vec3<u32>((_e75 % 4u), ((_e77 / 4u) % 4u), (_e80 / 16u)));
            let _e84 = xyz;
            let _e85 = gridSize_u0028_();
            if any((_e84 >= _e85)) {
                continue;
            }
            let _e88 = xyz;
            param_3 = _e88;
            let _e89 = (*level_2);
            param_4 = _e89;
            let _e90 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_3), (&param_4));
            p_1 = _e90;
            let _e91 = p_1;
            let _e92 = (*n);
            let _e94 = (*level_2);
            let _e95 = ((_e91 / _e92) != _e94);
            phi_249_ = _e95;
            if !(_e95) {
                let _e97 = p_1;
                let _e100 = unnamed.plan[_e97];
                phi_249_ = ((_e100 & 2147483648u) != 0u);
            }
            let _e104 = phi_249_;
            phi_271_ = _e104;
            if !(_e104) {
                let _e106 = p_1;
                let _e111 = unnamed_1.probes[_e106].signal[1u];
                phi_271_ = (_e111 != 1f);
            }
            let _e114 = phi_271_;
            phi_285_ = _e114;
            if !(_e114) {
                let _e118 = unnamed.frame[0u];
                let _e119 = p_1;
                let _e124 = unnamed_1.probes[_e119].schedule[2u];
                phi_285_ = ((_e118 - bitcast<u32>(_e124)) > 6u);
            }
            let _e129 = phi_285_;
            if _e129 {
                continue;
            }
            let _e130 = p_1;
            let _e135 = unnamed_1.probes[_e130].signal[0u];
            let _e136 = sum;
            sum = (_e136 + _e135);
            let _e138 = count;
            count = (_e138 + bitcast<u32>(1i));
            continue;
        } else {
            break;
        }
        continuing {
            let _e141 = i;
            i = (_e141 + bitcast<u32>(1i));
        }
    }
    let _e144 = count;
    if (_e144 < 8u) {
        return 0u;
    }
    let _e146 = sum;
    let _e148 = count;
    if (abs(_e146) < (0.22f * f32(_e148))) {
        return 4u;
    }
    let _e152 = sum;
    return (4u | select(16u, 8u, (_e152 > 0f)));
}

fn main_1() {
    var p_2: u32;
    var n_1: u32;
    var level_3: u32;
    var param_5: u32;
    var param_6: u32;
    var param_7: u32;
    var i_1: u32;
    var phi_345_: bool;
    var phi_368_: bool;
    var phi_380_: bool;
    var phi_394_: bool;
    var phi_421_: bool;

    let _e48 = gl_GlobalInvocationID_1[0u];
    p_2 = _e48;
    let _e49 = p_2;
    let _e55 = (_e49 >= (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u));
    phi_345_ = _e55;
    if !(_e55) {
        let _e57 = p_2;
        phi_345_ = (_e57 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e64 = phi_345_;
    if _e64 {
        return;
    }
    let _e65 = levelSize_u0028_();
    n_1 = _e65;
    let _e66 = p_2;
    let _e67 = n_1;
    level_3 = (_e66 / _e67);
    let _e69 = level_3;
    let _e70 = (_e69 >= 2u);
    phi_368_ = _e70;
    if !(_e70) {
        let _e72 = level_3;
        let _e74 = n_1;
        phi_368_ = (((_e72 + 1u) * _e74) > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.probes)))));
    }
    let _e82 = phi_368_;
    phi_380_ = _e82;
    if !(_e82) {
        let _e84 = level_3;
        let _e86 = n_1;
        phi_380_ = (((_e84 + 1u) * _e86) > bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan)))));
    }
    let _e94 = phi_380_;
    phi_394_ = _e94;
    if !(_e94) {
        let _e96 = p_2;
        phi_394_ = (_e96 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_3.keys)))));
    }
    let _e103 = phi_394_;
    if _e103 {
        return;
    }
    let _e104 = p_2;
    let _e105 = p_2;
    let _e106 = n_1;
    param_5 = (_e105 % _e106);
    let _e108 = level_3;
    param_6 = _e108;
    let _e109 = n_1;
    param_7 = _e109;
    let _e110 = cellVote_u0028_u1_u003b_u1_u003b_u1_u003b((&param_5), (&param_6), (&param_7));
    unnamed_3.keys[_e104] = vec2<u32>(_e110, 0u);
    let _e116 = unnamed.frame[0u];
    let _e117 = (_e116 != 0u);
    phi_421_ = _e117;
    if _e117 {
        let _e118 = p_2;
        let _e121 = unnamed.plan[_e118];
        phi_421_ = ((_e121 & 2147483648u) == 0u);
    }
    let _e125 = phi_421_;
    if _e125 {
        return;
    }
    i_1 = 0u;
    loop {
        let _e126 = i_1;
        if (_e126 < 321u) {
            let _e128 = p_2;
            let _e130 = i_1;
            unnamed_2.atlas[((_e128 * 321u) + _e130)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e134 = i_1;
            i_1 = (_e134 + bitcast<u32>(1i));
        }
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
