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
var<private> gl_GlobalInvocationID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
var<workgroup> ddgiDecision: u32;

fn gridSize_u0028_() -> vec3<u32> {
    let _e36 = unnamed.counts;
    return clamp(_e36.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e36 = gridSize_u0028_();
    s = _e36;
    let _e38 = s[0u];
    let _e40 = s[1u];
    let _e43 = s[2u];
    return ((_e38 * _e40) * _e43);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local: vec4<u32>;

    let _e37 = (*level);
    if (_e37 == 0u) {
        let _e40 = unnamed.nearRing;
        local = _e40;
    } else {
        let _e42 = unnamed.farRing;
        local = _e42;
    }
    let _e43 = local;
    let _e45 = gridSize_u0028_();
    return (_e43.xyz % _e45);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p: vec3<u32>;
    var param: u32;

    let _e40 = gridSize_u0028_();
    s_1 = _e40;
    let _e43 = unnamed.frame[3u];
    if (_e43 == 0u) {
        let _e46 = (*logical)[0u];
        let _e48 = s_1[0u];
        let _e50 = (*logical)[1u];
        let _e52 = s_1[1u];
        let _e54 = (*logical)[2u];
        return (_e46 + (_e48 * (_e50 + (_e52 * _e54))));
    }
    let _e59 = (*logical);
    let _e60 = (*level_1);
    param = _e60;
    let _e61 = ring_u0028_u1_u003b((&param));
    let _e63 = s_1;
    p = ((_e59 + _e61) % _e63);
    let _e65 = (*level_1);
    let _e66 = levelSize_u0028_();
    let _e69 = p[0u];
    let _e72 = s_1[0u];
    let _e74 = p[1u];
    let _e76 = s_1[1u];
    let _e78 = p[2u];
    return (((_e65 * _e66) + _e69) + (_e72 * (_e74 + (_e76 * _e78))));
}

fn inGrid_u0028_vi3_u003b(p_1: ptr<function, vec3<i32>>) -> bool {
    var phi_218_: bool;

    let _e36 = (*p_1);
    let _e38 = all((_e36 >= vec3<i32>(0i, 0i, 0i)));
    phi_218_ = _e38;
    if _e38 {
        let _e39 = (*p_1);
        let _e40 = gridSize_u0028_();
        phi_218_ = all((_e39 < bitcast<vec3<i32>>(_e40)));
    }
    let _e45 = phi_218_;
    return _e45;
}

fn logicalCoord_u0028_u1_u003b(slot: ptr<function, u32>) -> vec3<i32> {
    var s_2: vec3<u32>;
    var p_2: vec3<u32>;
    var param_1: u32;

    let _e39 = gridSize_u0028_();
    s_2 = _e39;
    let _e40 = (*slot);
    let _e42 = s_2[0u];
    let _e44 = (*slot);
    let _e46 = s_2[0u];
    let _e49 = s_2[1u];
    let _e51 = (*slot);
    let _e53 = s_2[0u];
    let _e55 = s_2[1u];
    let _e59 = s_2[2u];
    p_2 = vec3<u32>((_e40 % _e42), ((_e44 / _e46) % _e49), ((_e51 / (_e53 * _e55)) % _e59));
    let _e62 = p_2;
    let _e63 = s_2;
    let _e65 = (*slot);
    let _e66 = levelSize_u0028_();
    param_1 = (_e65 / _e66);
    let _e68 = ring_u0028_u1_u003b((&param_1));
    let _e70 = s_2;
    return bitcast<vec3<i32>>((((_e62 + _e63) - _e68) % _e70));
}

fn storeRow_u0028_u1_u003b_vu4_u003b(row: ptr<function, u32>, data: ptr<function, vec4<u32>>) {
    var i: u32;

    i = 0u;
    loop {
        let _e38 = i;
        if (_e38 < 4u) {
            let _e40 = (*row);
            let _e42 = i;
            let _e44 = i;
            let _e46 = (*data)[_e44];
            atomicStore((&unnamed_1.words[((4u * _e40) + _e42)]), _e46);
            continue;
        } else {
            break;
        }
        continuing {
            let _e49 = i;
            i = (_e49 + bitcast<u32>(1i));
        }
    }
    return;
}

fn panelCount_u0028_() -> u32 {
    let _e37 = unnamed.counts[3u];
    return min(_e37, 8u);
}

fn proposal_u0028_u1_u003b(slot_1: ptr<function, u32>) -> u32 {
    let _e36 = (*slot_1);
    return (28u + (2u * _e36));
}

fn main_1() {
    var p_3: u32;
    var slots: u32;
    var param_2: u32;
    var i_1: u32;
    var at: u32;
    var param_3: u32;
    var param_4: vec4<u32>;
    var param_5: u32;
    var param_6: vec4<u32>;
    var param_7: u32;
    var param_8: vec4<u32>;
    var at_1: u32;
    var param_9: u32;
    var flags: u32;
    var logical_1: vec3<i32>;
    var param_10: u32;
    var z: i32;
    var y: i32;
    var x: i32;
    var neighbour: vec3<i32>;
    var param_11: vec3<i32>;
    var other: u32;
    var param_12: vec3<u32>;
    var param_13: u32;
    var param_14: u32;
    var reset: bool;
    var i_2: u32;
    var local_1: vec3<f32>;
    var phi_275_: bool;
    var phi_430_: bool;

    let _e64 = gl_GlobalInvocationID_1[0u];
    p_3 = _e64;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u);
    let _e70 = p_3;
    let _e71 = slots;
    let _e72 = (_e70 >= _e71);
    phi_275_ = _e72;
    if !(_e72) {
        let _e74 = slots;
        param_2 = _e74;
        let _e75 = proposal_u0028_u1_u003b((&param_2));
        phi_275_ = (_e75 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.words)))) / 4u));
    }
    let _e83 = phi_275_;
    if _e83 {
        return;
    }
    let _e84 = p_3;
    if (_e84 == 0u) {
        let _e86 = panelCount_u0028_();
        atomicStore((&unnamed_1.words[12i]), _e86);
        i_1 = 0u;
        loop {
            let _e89 = i_1;
            let _e90 = panelCount_u0028_();
            if (_e89 < _e90) {
                let _e92 = i_1;
                at = (4u + (3u * _e92));
                let _e95 = i_1;
                let _e99 = unnamed.panels[_e95].center;
                let _e101 = at;
                param_3 = _e101;
                param_4 = bitcast<vec4<u32>>(_e99);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_3), (&param_4));
                let _e102 = at;
                let _e104 = i_1;
                let _e108 = unnamed.panels[_e104].u;
                param_5 = (_e102 + 1u);
                param_6 = bitcast<vec4<u32>>(_e108);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_5), (&param_6));
                let _e110 = at;
                let _e112 = i_1;
                let _e116 = unnamed.panels[_e112].v;
                param_7 = (_e110 + 2u);
                param_8 = bitcast<vec4<u32>>(_e116);
                storeRow_u0028_u1_u003b_vu4_u003b((&param_7), (&param_8));
                continue;
            } else {
                break;
            }
            continuing {
                let _e118 = i_1;
                i_1 = (_e118 + bitcast<u32>(1i));
            }
        }
    }
    let _e121 = p_3;
    param_9 = _e121;
    let _e122 = proposal_u0028_u1_u003b((&param_9));
    at_1 = _e122;
    let _e123 = at_1;
    let _e128 = atomicLoad((&unnamed_1.words[((4u * _e123) + 3u)]));
    flags = _e128;
    let _e129 = flags;
    if (_e129 != 0u) {
        let _e131 = p_3;
        param_10 = _e131;
        let _e132 = logicalCoord_u0028_u1_u003b((&param_10));
        logical_1 = _e132;
        z = -1i;
        loop {
            let _e133 = z;
            if (_e133 <= 1i) {
                y = -1i;
                loop {
                    let _e135 = y;
                    if (_e135 <= 1i) {
                        x = -1i;
                        loop {
                            let _e137 = x;
                            if (_e137 <= 1i) {
                                let _e139 = logical_1;
                                let _e140 = x;
                                let _e141 = y;
                                let _e142 = z;
                                neighbour = (_e139 + vec3<i32>(_e140, _e141, _e142));
                                let _e145 = neighbour;
                                param_11 = _e145;
                                let _e146 = inGrid_u0028_vi3_u003b((&param_11));
                                if !(_e146) {
                                    continue;
                                }
                                let _e148 = neighbour;
                                let _e150 = p_3;
                                let _e151 = levelSize_u0028_();
                                param_12 = bitcast<vec3<u32>>(_e148);
                                param_13 = (_e150 / _e151);
                                let _e153 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_12), (&param_13));
                                other = _e153;
                                let _e154 = other;
                                let _e155 = slots;
                                let _e157 = other;
                                let _e158 = p_3;
                                if ((_e154 < _e155) && (_e157 != _e158)) {
                                    let _e161 = other;
                                    param_14 = _e161;
                                    let _e162 = proposal_u0028_u1_u003b((&param_14));
                                    let _e167 = atomicOr((&unnamed_1.words[(4u * (_e162 + 1u))]), 1u);
                                }
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e168 = x;
                                x = (_e168 + 1i);
                            }
                        }
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e170 = y;
                        y = (_e170 + 1i);
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e172 = z;
                z = (_e172 + 1i);
            }
        }
    }
    let _e174 = flags;
    let _e176 = ((_e174 & 1u) != 0u);
    phi_430_ = _e176;
    if !(_e176) {
        let _e180 = unnamed.frame[0u];
        phi_430_ = (_e180 == 0u);
    }
    let _e183 = phi_430_;
    reset = _e183;
    let _e184 = reset;
    if !(_e184) {
        return;
    }
    i_2 = 0u;
    loop {
        let _e186 = i_2;
        if (_e186 < 320u) {
            let _e188 = p_3;
            let _e190 = i_2;
            unnamed_2.atlas[((_e188 * 321u) + _e190)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e194 = i_2;
            i_2 = (_e194 + bitcast<u32>(1i));
        }
    }
    let _e197 = p_3;
    let _e200 = flags;
    if ((_e200 & 1u) != 0u) {
        let _e203 = at_1;
        let _e207 = atomicLoad((&unnamed_1.words[(4u * _e203)]));
        let _e208 = at_1;
        let _e213 = atomicLoad((&unnamed_1.words[((4u * _e208) + 1u)]));
        let _e214 = at_1;
        let _e219 = atomicLoad((&unnamed_1.words[((4u * _e214) + 2u)]));
        local_1 = bitcast<vec3<f32>>(vec3<u32>(_e207, _e213, _e219));
    } else {
        local_1 = vec3<f32>(0f, 0f, 0f);
    }
    let _e222 = local_1;
    unnamed_2.atlas[((_e197 * 321u) + 320u)] = vec4<f32>(_e222.x, _e222.y, _e222.z, 0f);
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
