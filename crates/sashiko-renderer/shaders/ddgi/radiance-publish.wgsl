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
}

struct History {
    atlas: array<vec4<f32>>,
}

@group(0) @binding(1)
var<uniform> unnamed: Frame;
@group(0) @binding(2)
var result: texture_storage_2d<rgba16float,write>;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationIndex_1: u32;
var<private> gl_NumWorkGroups_1: vec3<u32>;
@group(0) @binding(0)
var<storage> unnamed_1: History;
var<workgroup> radiance: array<vec4<f32>, 64>;
var<workgroup> ddgiDecision: u32;

fn foldedIndex_u0028_vu2_u003b_u1_u003b(p: ptr<function, vec2<u32>>, size: ptr<function, u32>) -> u32 {
    var last: u32;
    var xBorder: bool;
    var yBorder: bool;
    var phi_91_: bool;
    var phi_103_: bool;

    let _e54 = (*size);
    last = (_e54 + 1u);
    let _e57 = (*p)[0u];
    let _e58 = (_e57 == 0u);
    phi_91_ = _e58;
    if !(_e58) {
        let _e61 = (*p)[0u];
        let _e62 = last;
        phi_91_ = (_e61 == _e62);
    }
    let _e65 = phi_91_;
    xBorder = _e65;
    let _e67 = (*p)[1u];
    let _e68 = (_e67 == 0u);
    phi_103_ = _e68;
    if !(_e68) {
        let _e71 = (*p)[1u];
        let _e72 = last;
        phi_103_ = (_e71 == _e72);
    }
    let _e75 = phi_103_;
    yBorder = _e75;
    let _e76 = xBorder;
    let _e77 = yBorder;
    if (_e76 && _e77) {
        let _e79 = last;
        let _e80 = (*p);
        let _e83 = (*size);
        (*p) = clamp((vec2(_e79) - _e80), vec2<u32>(1u, 1u), vec2(_e83));
    } else {
        let _e86 = xBorder;
        if _e86 {
            let _e88 = (*p)[0u];
            let _e89 = (*size);
            let _e91 = last;
            let _e93 = (*p)[1u];
            (*p) = vec2<u32>(clamp(_e88, 1u, _e89), (_e91 - _e93));
        } else {
            let _e96 = yBorder;
            if _e96 {
                let _e97 = last;
                let _e99 = (*p)[0u];
                let _e102 = (*p)[1u];
                let _e103 = (*size);
                (*p) = vec2<u32>((_e97 - _e99), clamp(_e102, 1u, _e103));
            }
        }
    }
    let _e107 = (*p)[0u];
    let _e108 = (*size);
    let _e111 = (*p)[1u];
    return (_e107 + ((_e108 + 2u) * _e111));
}

fn tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b(probe: ptr<function, u32>, row: ptr<function, u32>, size_1: ptr<function, u32>) -> vec2<i32> {
    var columns: u32;

    let _e53 = (*size_1);
    columns = (2048u / _e53);
    let _e55 = (*probe);
    let _e56 = columns;
    let _e58 = (*size_1);
    let _e61 = (*row);
    let _e62 = (*probe);
    let _e63 = columns;
    let _e65 = (*size_1);
    return vec2<i32>(bitcast<i32>(((_e55 % _e56) * _e58)), bitcast<i32>((_e61 + ((_e62 / _e63) * _e65))));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local: vec4<f32>;

    let _e51 = (*level);
    if (_e51 == 0u) {
        let _e54 = unnamed.stepLimit;
        local = _e54;
    } else {
        let _e56 = unnamed.farStepLimit;
        local = _e56;
    }
    let _e57 = local;
    return _e57;
}

fn levelOrigin_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_1: vec4<f32>;

    let _e51 = (*level_1);
    if (_e51 == 0u) {
        let _e54 = unnamed.originBias;
        local_1 = _e54;
    } else {
        let _e56 = unnamed.farOriginBias;
        local_1 = _e56;
    }
    let _e57 = local_1;
    return _e57;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e50 = unnamed.counts;
    return clamp(_e50.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn headerPixel_u0028_u1_u003b_u1_u003b(index: ptr<function, u32>, level_2: ptr<function, u32>) -> vec4<f32> {
    var flags: u32;
    var origin: vec4<f32>;
    var param: u32;
    var stepM: vec4<f32>;
    var param_1: u32;
    var header: vec4<f32>;
    var local_2: vec4<f32>;
    var bits: u32;
    var phi_329_: bool;

    let _e59 = (*index);
    if (_e59 == 0u) {
        let _e63 = unnamed.frame[3u];
        let _e67 = unnamed.frame[1u];
        flags = (clamp(_e63, 1u, 2u) + select(0u, 2u, (_e67 != 0u)));
        let _e71 = flags;
        flags = (_e71 + 4u);
        let _e73 = gridSize_u0028_();
        let _e74 = vec3<f32>(_e73);
        let _e75 = flags;
        let _e78 = unnamed.sky[3u];
        return vec4<f32>(_e74.x, _e74.y, _e74.z, f32((_e75 + select(0u, 8u, (_e78 > 0f)))));
    }
    let _e87 = (*index);
    let _e88 = (_e87 == 9u);
    phi_329_ = _e88;
    if _e88 {
        let _e91 = unnamed.sky[3u];
        phi_329_ = (_e91 > 0f);
    }
    let _e94 = phi_329_;
    if _e94 {
        let _e96 = unnamed.sky;
        let _e97 = _e96.xyz;
        return vec4<f32>(_e97.x, _e97.y, _e97.z, 0f);
    }
    let _e102 = (*index);
    if (_e102 > 8u) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e104 = (*level_2);
    param = _e104;
    let _e105 = levelOrigin_u0028_u1_u003b((&param));
    origin = _e105;
    let _e106 = (*level_2);
    param_1 = _e106;
    let _e107 = levelStep_u0028_u1_u003b((&param_1));
    stepM = _e107;
    let _e108 = (*index);
    if (_e108 <= 4u) {
        let _e110 = origin;
        let _e111 = _e110.xyz;
        let _e113 = stepM[0u];
        local_2 = vec4<f32>(_e111.x, _e111.y, _e111.z, _e113);
    } else {
        let _e118 = stepM;
        let _e119 = _e118.yz;
        let _e121 = origin[3u];
        let _e123 = stepM[3u];
        local_2 = vec4<f32>(_e119.x, _e119.y, _e121, _e123);
    }
    let _e127 = local_2;
    header = _e127;
    let _e128 = (*index);
    let _e132 = header[((_e128 - 1u) % 4u)];
    bits = bitcast<u32>(_e132);
    let _e134 = bits;
    return vec4<f32>(((vec4(_e134) >> bitcast<vec4<u32>>(vec4<u32>(0u, 8u, 16u, 24u))) & vec4(255u)));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e50 = gridSize_u0028_();
    s = _e50;
    let _e52 = s[0u];
    let _e54 = s[1u];
    let _e57 = s[2u];
    return ((_e52 * _e54) * _e57);
}

fn ring_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec3<u32> {
    var local_3: vec4<u32>;

    let _e51 = (*level_3);
    if (_e51 == 0u) {
        let _e54 = unnamed.nearRing;
        local_3 = _e54;
    } else {
        let _e56 = unnamed.farRing;
        local_3 = _e56;
    }
    let _e57 = local_3;
    let _e59 = gridSize_u0028_();
    return (_e57.xyz % _e59);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p_1: vec3<u32>;
    var param_2: u32;

    let _e54 = gridSize_u0028_();
    s_1 = _e54;
    let _e57 = unnamed.frame[3u];
    if (_e57 == 0u) {
        let _e60 = (*logical)[0u];
        let _e62 = s_1[0u];
        let _e64 = (*logical)[1u];
        let _e66 = s_1[1u];
        let _e68 = (*logical)[2u];
        return (_e60 + (_e62 * (_e64 + (_e66 * _e68))));
    }
    let _e73 = (*logical);
    let _e74 = (*level_4);
    param_2 = _e74;
    let _e75 = ring_u0028_u1_u003b((&param_2));
    let _e77 = s_1;
    p_1 = ((_e73 + _e75) % _e77);
    let _e79 = (*level_4);
    let _e80 = levelSize_u0028_();
    let _e83 = p_1[0u];
    let _e86 = s_1[0u];
    let _e88 = p_1[1u];
    let _e90 = s_1[1u];
    let _e92 = p_1[2u];
    return (((_e79 * _e80) + _e83) + (_e86 * (_e88 + (_e90 * _e92))));
}

fn tileHeight_u0028_u1_u003b_u1_u003b(probes: ptr<function, u32>, size_2: ptr<function, u32>) -> u32 {
    var columns_1: u32;

    let _e52 = (*size_2);
    columns_1 = (2048u / _e52);
    let _e54 = (*probes);
    let _e55 = columns_1;
    let _e58 = columns_1;
    let _e60 = (*size_2);
    return ((((_e54 + _e55) - 1u) / _e58) * _e60);
}

fn padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b(probes_1: ptr<function, u32>, row_1: ptr<function, u32>, size_3: ptr<function, u32>, lane: ptr<function, u32>, lanes: ptr<function, u32>) {
    var columns_2: u32;
    var height: u32;
    var param_3: u32;
    var param_4: u32;
    var margin: u32;
    var j: u32;
    var area: u32;
    var j_1: u32;
    var param_5: u32;
    var param_6: u32;
    var param_7: u32;

    let _e65 = (*size_3);
    columns_2 = (2048u / _e65);
    let _e67 = (*probes_1);
    param_3 = _e67;
    let _e68 = (*size_3);
    param_4 = _e68;
    let _e69 = tileHeight_u0028_u1_u003b_u1_u003b((&param_3), (&param_4));
    height = _e69;
    let _e70 = columns_2;
    let _e71 = (*size_3);
    margin = (2048u - (_e70 * _e71));
    let _e74 = (*lane);
    j = _e74;
    loop {
        let _e75 = j;
        let _e76 = margin;
        let _e77 = height;
        if (_e75 < (_e76 * _e77)) {
            let _e80 = columns_2;
            let _e81 = (*size_3);
            let _e83 = j;
            let _e84 = margin;
            let _e89 = (*row_1);
            let _e90 = j;
            let _e91 = margin;
            textureStore(result, vec2<i32>(bitcast<i32>(((_e80 * _e81) + (_e83 % max(1u, _e84)))), bitcast<i32>((_e89 + (_e90 / max(1u, _e91))))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e97 = (*lanes);
            let _e98 = j;
            j = (_e98 + _e97);
        }
    }
    let _e100 = (*size_3);
    let _e101 = (*size_3);
    area = (_e100 * _e101);
    let _e103 = (*lane);
    j_1 = _e103;
    loop {
        let _e104 = j_1;
        let _e105 = height;
        let _e106 = (*size_3);
        let _e108 = columns_2;
        let _e110 = (*probes_1);
        let _e112 = area;
        if (_e104 < ((((_e105 / _e106) * _e108) - _e110) * _e112)) {
            let _e115 = (*probes_1);
            let _e116 = j_1;
            let _e117 = area;
            param_5 = (_e115 + (_e116 / _e117));
            let _e120 = (*row_1);
            param_6 = _e120;
            let _e121 = (*size_3);
            param_7 = _e121;
            let _e122 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_5), (&param_6), (&param_7));
            let _e123 = j_1;
            let _e124 = (*size_3);
            let _e127 = j_1;
            let _e128 = (*size_3);
            let _e130 = (*size_3);
            textureStore(result, (_e122 + vec2<i32>(bitcast<i32>((_e123 % _e124)), bitcast<i32>(((_e127 / _e128) % _e130)))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e135 = (*lanes);
            let _e136 = j_1;
            j_1 = (_e136 + _e135);
        }
    }
    return;
}

fn storeLinear_u0028_u1_u003b_vf4_u003b(at: ptr<function, u32>, value: ptr<function, vec4<f32>>) {
    let _e51 = (*at);
    let _e54 = (*at);
    let _e58 = (*value);
    textureStore(result, vec2<i32>(bitcast<i32>((_e51 % 2048u)), bitcast<i32>((_e54 / 2048u))), clamp(_e58, vec4(-65504f), vec4(65504f)));
    return;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>, gl_NumWorkGroupsArg: vec3<u32>) {
    var group: u32;
    var bin: u32;
    var levels: u32;
    var count: u32;
    var probes_2: u32;
    var end: u32;
    var lightRow: u32;
    var depthRow: u32;
    var param_8: u32;
    var param_9: u32;
    var row_2: u32;
    var param_10: u32;
    var param_11: u32;
    var height_1: u32;
    var param_12: u32;
    var param_13: u32;
    var size_4: vec2<i32>;
    var mismatch: u32;
    var y: u32;
    var x: u32;
    var lane_1: u32;
    var lanes_1: u32;
    var j_2: u32;
    var param_14: u32;
    var param_15: vec4<f32>;
    var param_16: u32;
    var param_17: u32;
    var param_18: u32;
    var param_19: u32;
    var param_20: u32;
    var param_21: u32;
    var param_22: u32;
    var param_23: u32;
    var param_24: u32;
    var param_25: u32;
    var param_26: u32;
    var param_27: u32;
    var param_28: u32;
    var param_29: u32;
    var param_30: u32;
    var level_5: u32;
    var p_2: u32;
    var s_2: vec3<u32>;
    var src: u32;
    var param_31: vec3<u32>;
    var param_32: u32;
    var stepM_1: vec4<f32>;
    var param_33: u32;
    var param_34: u32;
    var param_35: u32;
    var param_36: u32;
    var param_37: vec4<f32>;
    var info: vec4<f32>;
    var param_38: u32;
    var param_39: vec4<f32>;
    var activeProbe: bool;
    var light: vec4<f32>;
    var local_4: vec4<f32>;
    var param_40: u32;
    var param_41: u32;
    var param_42: u32;
    var c: u32;
    var i: u32;
    var value_1: vec4<f32>;
    var local_5: vec4<f32>;
    var history: vec4<f32>;
    var texel: u32;
    var param_43: u32;
    var param_44: u32;
    var param_45: u32;
    var local_6: vec4<f32>;
    var i_1: u32;
    var offset: vec2<u32>;
    var folded: u32;
    var param_46: vec2<u32>;
    var param_47: u32;
    var sampleIndex: u32;
    var param_48: u32;
    var param_49: u32;
    var param_50: u32;

    let _e130 = gl_WorkGroupIDArg[0u];
    group = _e130;
    let _e131 = gl_LocalInvocationIndex_1;
    bin = _e131;
    let _e134 = unnamed.frame[3u];
    levels = clamp(_e134, 1u, 2u);
    let _e136 = levelSize_u0028_();
    count = _e136;
    let _e137 = count;
    let _e138 = levels;
    probes_2 = (_e137 * _e138);
    let _e140 = levels;
    let _e142 = probes_2;
    end = ((16u * _e140) + _e142);
    let _e144 = end;
    lightRow = (((_e144 + 2048u) - 1u) / 2048u);
    let _e148 = lightRow;
    let _e149 = probes_2;
    param_8 = _e149;
    param_9 = 8u;
    let _e150 = tileHeight_u0028_u1_u003b_u1_u003b((&param_8), (&param_9));
    depthRow = (_e148 + _e150);
    let _e152 = depthRow;
    let _e153 = probes_2;
    param_10 = _e153;
    param_11 = 16u;
    let _e154 = tileHeight_u0028_u1_u003b_u1_u003b((&param_10), (&param_11));
    row_2 = (_e152 + _e154);
    let _e156 = row_2;
    height_1 = _e156;
    let _e157 = probes_2;
    param_12 = _e157;
    param_13 = 10u;
    let _e158 = tileHeight_u0028_u1_u003b_u1_u003b((&param_12), (&param_13));
    let _e159 = height_1;
    height_1 = (_e159 + _e158);
    let _e161 = textureDimensions(result);
    size_4 = vec2<i32>(_e161);
    let _e163 = probes_2;
    let _e165 = gl_NumWorkGroupsArg[0u];
    let _e168 = size_4[0u];
    let _e173 = size_4[1u];
    let _e175 = height_1;
    let _e178 = probes_2;
    mismatch = ((((_e163 ^ _e165) | (bitcast<u32>(_e168) ^ 2048u)) | (bitcast<u32>(_e173) ^ _e175)) | select(0u, 1u, (_e178 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u))));
    let _e187 = mismatch;
    if (_e187 != 0u) {
        let _e189 = group;
        y = _e189;
        loop {
            let _e190 = y;
            let _e192 = size_4[1u];
            if (_e190 < bitcast<u32>(_e192)) {
                let _e195 = bin;
                x = _e195;
                loop {
                    let _e196 = x;
                    let _e198 = size_4[0u];
                    if (_e196 < bitcast<u32>(_e198)) {
                        let _e201 = x;
                        let _e203 = y;
                        textureStore(result, vec2<i32>(bitcast<i32>(_e201), bitcast<i32>(_e203)), vec4<f32>(0f, 0f, 0f, 0f));
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e206 = x;
                        x = (_e206 + 64u);
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e209 = gl_NumWorkGroupsArg[0u];
                let _e210 = y;
                y = (_e210 + _e209);
            }
        }
        return;
    }
    let _e212 = group;
    let _e214 = bin;
    lane_1 = ((_e212 * 64u) + _e214);
    let _e216 = probes_2;
    lanes_1 = (_e216 * 64u);
    let _e218 = lane_1;
    j_2 = _e218;
    loop {
        let _e219 = j_2;
        let _e220 = lightRow;
        let _e222 = end;
        if (_e219 < ((_e220 * 2048u) - _e222)) {
            let _e225 = end;
            let _e226 = j_2;
            param_14 = (_e225 + _e226);
            param_15 = vec4<f32>(0f, 0f, 0f, 0f);
            storeLinear_u0028_u1_u003b_vf4_u003b((&param_14), (&param_15));
            continue;
        } else {
            break;
        }
        continuing {
            let _e228 = lanes_1;
            let _e229 = j_2;
            j_2 = (_e229 + _e228);
        }
    }
    let _e231 = probes_2;
    param_16 = _e231;
    let _e232 = lightRow;
    param_17 = _e232;
    param_18 = 8u;
    let _e233 = lane_1;
    param_19 = _e233;
    let _e234 = lanes_1;
    param_20 = _e234;
    padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_16), (&param_17), (&param_18), (&param_19), (&param_20));
    let _e235 = probes_2;
    param_21 = _e235;
    let _e236 = depthRow;
    param_22 = _e236;
    param_23 = 16u;
    let _e237 = lane_1;
    param_24 = _e237;
    let _e238 = lanes_1;
    param_25 = _e238;
    padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_21), (&param_22), (&param_23), (&param_24), (&param_25));
    let _e239 = probes_2;
    param_26 = _e239;
    let _e240 = row_2;
    param_27 = _e240;
    param_28 = 10u;
    let _e241 = lane_1;
    param_29 = _e241;
    let _e242 = lanes_1;
    param_30 = _e242;
    padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_26), (&param_27), (&param_28), (&param_29), (&param_30));
    let _e243 = group;
    let _e244 = count;
    level_5 = (_e243 / _e244);
    let _e246 = group;
    let _e247 = count;
    p_2 = (_e246 % _e247);
    let _e249 = gridSize_u0028_();
    s_2 = _e249;
    let _e250 = p_2;
    let _e252 = s_2[0u];
    let _e254 = p_2;
    let _e256 = s_2[0u];
    let _e259 = s_2[1u];
    let _e261 = p_2;
    let _e263 = s_2[0u];
    let _e265 = s_2[1u];
    param_31 = vec3<u32>((_e250 % _e252), ((_e254 / _e256) % _e259), (_e261 / (_e263 * _e265)));
    let _e269 = level_5;
    param_32 = _e269;
    let _e270 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_31), (&param_32));
    src = (_e270 * 321u);
    let _e272 = level_5;
    param_33 = _e272;
    let _e273 = levelStep_u0028_u1_u003b((&param_33));
    stepM_1 = _e273;
    let _e274 = p_2;
    let _e276 = bin;
    if ((_e274 == 0u) && (_e276 < 16u)) {
        let _e279 = level_5;
        let _e281 = bin;
        let _e283 = bin;
        param_34 = _e283;
        let _e284 = level_5;
        param_35 = _e284;
        let _e285 = headerPixel_u0028_u1_u003b_u1_u003b((&param_34), (&param_35));
        param_36 = ((_e279 * 16u) + _e281);
        param_37 = _e285;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_36), (&param_37));
    }
    let _e286 = src;
    let _e290 = unnamed_1.atlas[(_e286 + 320u)];
    info = _e290;
    let _e291 = bin;
    if (_e291 == 0u) {
        let _e293 = stepM_1;
        let _e295 = info;
        let _e297 = (_e295.xyz / _e293.xyz);
        info[0u] = _e297.x;
        info[1u] = _e297.y;
        info[2u] = _e297.z;
        let _e304 = levels;
        let _e306 = group;
        param_38 = ((_e304 * 16u) + _e306);
        let _e308 = info;
        param_39 = _e308;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_38), (&param_39));
    }
    let _e310 = info[3u];
    activeProbe = (_e310 > 0f);
    let _e312 = activeProbe;
    if _e312 {
        let _e313 = src;
        let _e314 = bin;
        let _e318 = unnamed_1.atlas[(_e313 + _e314)];
        local_4 = _e318;
    } else {
        local_4 = vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e319 = local_4;
    light = _e319;
    let _e320 = group;
    param_40 = _e320;
    let _e321 = lightRow;
    param_41 = _e321;
    param_42 = 8u;
    let _e322 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_40), (&param_41), (&param_42));
    let _e323 = bin;
    let _e326 = bin;
    let _e331 = light;
    textureStore(result, (_e322 + vec2<i32>(bitcast<i32>((_e323 % 8u)), bitcast<i32>((_e326 / 8u)))), clamp(_e331, vec4(-65504f), vec4(65504f)));
    c = 0u;
    loop {
        let _e335 = c;
        if (_e335 < 4u) {
            let _e337 = bin;
            let _e339 = c;
            i = ((64u + _e337) + (64u * _e339));
            let _e342 = activeProbe;
            if _e342 {
                let _e343 = src;
                let _e344 = i;
                let _e348 = unnamed_1.atlas[(_e343 + _e344)];
                local_5 = _e348;
            } else {
                local_5 = vec4<f32>(0f, 0f, 0f, 0f);
            }
            let _e349 = local_5;
            value_1 = _e349;
            let _e350 = c;
            let _e352 = value_1[3u];
            history[_e350] = _e352;
            let _e355 = stepM_1[3u];
            let _e357 = stepM_1[3u];
            let _e359 = stepM_1[3u];
            let _e362 = value_1;
            let _e364 = (_e362.xy / vec2<f32>(_e355, (_e357 * _e359)));
            value_1[0u] = _e364.x;
            value_1[1u] = _e364.y;
            let _e369 = i;
            texel = (_e369 - 64u);
            let _e371 = group;
            param_43 = _e371;
            let _e372 = depthRow;
            param_44 = _e372;
            param_45 = 16u;
            let _e373 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_43), (&param_44), (&param_45));
            let _e374 = texel;
            let _e377 = texel;
            let _e382 = value_1;
            textureStore(result, (_e373 + vec2<i32>(bitcast<i32>((_e374 % 16u)), bitcast<i32>((_e377 / 16u)))), clamp(_e382, vec4(-65504f), vec4(65504f)));
            continue;
        } else {
            break;
        }
        continuing {
            let _e386 = c;
            c = (_e386 + bitcast<u32>(1i));
        }
    }
    let _e389 = bin;
    let _e391 = history[3u];
    if (_e391 > 0.00000001f) {
        let _e393 = history;
        let _e396 = history[3u];
        let _e401 = clamp((_e393.xyz / vec3(_e396)), vec3(0f), vec3(65504f));
        local_6 = vec4<f32>(_e401.x, _e401.y, _e401.z, 1f);
    } else {
        local_6 = vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e406 = local_6;
    radiance[_e389] = _e406;
    workgroupBarrier();
    let _e408 = bin;
    i_1 = _e408;
    loop {
        let _e409 = i_1;
        if (_e409 < 100u) {
            let _e411 = i_1;
            let _e413 = i_1;
            offset = vec2<u32>((_e411 % 10u), (_e413 / 10u));
            let _e416 = offset;
            param_46 = _e416;
            param_47 = 8u;
            let _e417 = foldedIndex_u0028_vu2_u003b_u1_u003b((&param_46), (&param_47));
            folded = _e417;
            let _e418 = folded;
            let _e422 = folded;
            sampleIndex = (((((_e418 / 10u) - 1u) * 8u) + (_e422 % 10u)) - 1u);
            let _e426 = group;
            param_48 = _e426;
            let _e427 = row_2;
            param_49 = _e427;
            param_50 = 10u;
            let _e428 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_48), (&param_49), (&param_50));
            let _e429 = offset;
            let _e432 = sampleIndex;
            let _e434 = radiance[_e432];
            textureStore(result, (_e428 + bitcast<vec2<i32>>(_e429)), _e434);
            continue;
        } else {
            break;
        }
        continuing {
            let _e435 = i_1;
            i_1 = (_e435 + 64u);
        }
    }
    return;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(num_workgroups) gl_NumWorkGroups: vec3<u32>) {
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_NumWorkGroups_1 = gl_NumWorkGroups;
    main_1(gl_WorkGroupID, gl_NumWorkGroups);
}
