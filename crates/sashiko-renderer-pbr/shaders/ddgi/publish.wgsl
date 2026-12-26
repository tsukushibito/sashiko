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
var<workgroup> ddgiDecision: u32;

fn tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b(probe: ptr<function, u32>, row: ptr<function, u32>, size: ptr<function, u32>) -> vec2<i32> {
    var columns: u32;

    let _e46 = (*size);
    columns = (2048u / _e46);
    let _e48 = (*probe);
    let _e49 = columns;
    let _e51 = (*size);
    let _e54 = (*row);
    let _e55 = (*probe);
    let _e56 = columns;
    let _e58 = (*size);
    return vec2<i32>(bitcast<i32>(((_e48 % _e49) * _e51)), bitcast<i32>((_e54 + ((_e55 / _e56) * _e58))));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local: vec4<f32>;

    let _e44 = (*level);
    if (_e44 == 0u) {
        let _e47 = unnamed.stepLimit;
        local = _e47;
    } else {
        let _e49 = unnamed.farStepLimit;
        local = _e49;
    }
    let _e50 = local;
    return _e50;
}

fn levelOrigin_u0028_u1_u003b(level_1: ptr<function, u32>) -> vec4<f32> {
    var local_1: vec4<f32>;

    let _e44 = (*level_1);
    if (_e44 == 0u) {
        let _e47 = unnamed.originBias;
        local_1 = _e47;
    } else {
        let _e49 = unnamed.farOriginBias;
        local_1 = _e49;
    }
    let _e50 = local_1;
    return _e50;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e43 = unnamed.counts;
    return clamp(_e43.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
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
    var phi_242_: bool;

    let _e52 = (*index);
    if (_e52 == 0u) {
        let _e56 = unnamed.frame[3u];
        let _e60 = unnamed.frame[1u];
        flags = (clamp(_e56, 1u, 2u) + select(0u, 2u, (_e60 != 0u)));
        let _e64 = gridSize_u0028_();
        let _e65 = vec3<f32>(_e64);
        let _e66 = flags;
        let _e69 = unnamed.sky[3u];
        return vec4<f32>(_e65.x, _e65.y, _e65.z, f32((_e66 + select(0u, 8u, (_e69 > 0f)))));
    }
    let _e78 = (*index);
    let _e79 = (_e78 == 9u);
    phi_242_ = _e79;
    if _e79 {
        let _e82 = unnamed.sky[3u];
        phi_242_ = (_e82 > 0f);
    }
    let _e85 = phi_242_;
    if _e85 {
        let _e87 = unnamed.sky;
        let _e88 = _e87.xyz;
        return vec4<f32>(_e88.x, _e88.y, _e88.z, 0f);
    }
    let _e93 = (*index);
    if (_e93 > 8u) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e95 = (*level_2);
    param = _e95;
    let _e96 = levelOrigin_u0028_u1_u003b((&param));
    origin = _e96;
    let _e97 = (*level_2);
    param_1 = _e97;
    let _e98 = levelStep_u0028_u1_u003b((&param_1));
    stepM = _e98;
    let _e99 = (*index);
    if (_e99 <= 4u) {
        let _e101 = origin;
        let _e102 = _e101.xyz;
        let _e104 = stepM[0u];
        local_2 = vec4<f32>(_e102.x, _e102.y, _e102.z, _e104);
    } else {
        let _e109 = stepM;
        let _e110 = _e109.yz;
        let _e112 = origin[3u];
        let _e114 = stepM[3u];
        local_2 = vec4<f32>(_e110.x, _e110.y, _e112, _e114);
    }
    let _e118 = local_2;
    header = _e118;
    let _e119 = (*index);
    let _e123 = header[((_e119 - 1u) % 4u)];
    bits = bitcast<u32>(_e123);
    let _e125 = bits;
    return vec4<f32>(((vec4(_e125) >> bitcast<vec4<u32>>(vec4<u32>(0u, 8u, 16u, 24u))) & vec4(255u)));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e43 = gridSize_u0028_();
    s = _e43;
    let _e45 = s[0u];
    let _e47 = s[1u];
    let _e50 = s[2u];
    return ((_e45 * _e47) * _e50);
}

fn ring_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec3<u32> {
    var local_3: vec4<u32>;

    let _e44 = (*level_3);
    if (_e44 == 0u) {
        let _e47 = unnamed.nearRing;
        local_3 = _e47;
    } else {
        let _e49 = unnamed.farRing;
        local_3 = _e49;
    }
    let _e50 = local_3;
    let _e52 = gridSize_u0028_();
    return (_e50.xyz % _e52);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_4: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p: vec3<u32>;
    var param_2: u32;

    let _e47 = gridSize_u0028_();
    s_1 = _e47;
    let _e50 = unnamed.frame[3u];
    if (_e50 == 0u) {
        let _e53 = (*logical)[0u];
        let _e55 = s_1[0u];
        let _e57 = (*logical)[1u];
        let _e59 = s_1[1u];
        let _e61 = (*logical)[2u];
        return (_e53 + (_e55 * (_e57 + (_e59 * _e61))));
    }
    let _e66 = (*logical);
    let _e67 = (*level_4);
    param_2 = _e67;
    let _e68 = ring_u0028_u1_u003b((&param_2));
    let _e70 = s_1;
    p = ((_e66 + _e68) % _e70);
    let _e72 = (*level_4);
    let _e73 = levelSize_u0028_();
    let _e76 = p[0u];
    let _e79 = s_1[0u];
    let _e81 = p[1u];
    let _e83 = s_1[1u];
    let _e85 = p[2u];
    return (((_e72 * _e73) + _e76) + (_e79 * (_e81 + (_e83 * _e85))));
}

fn tileHeight_u0028_u1_u003b_u1_u003b(probes: ptr<function, u32>, size_1: ptr<function, u32>) -> u32 {
    var columns_1: u32;

    let _e45 = (*size_1);
    columns_1 = (2048u / _e45);
    let _e47 = (*probes);
    let _e48 = columns_1;
    let _e51 = columns_1;
    let _e53 = (*size_1);
    return ((((_e47 + _e48) - 1u) / _e51) * _e53);
}

fn padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b(probes_1: ptr<function, u32>, row_1: ptr<function, u32>, size_2: ptr<function, u32>, lane: ptr<function, u32>, lanes: ptr<function, u32>) {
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

    let _e58 = (*size_2);
    columns_2 = (2048u / _e58);
    let _e60 = (*probes_1);
    param_3 = _e60;
    let _e61 = (*size_2);
    param_4 = _e61;
    let _e62 = tileHeight_u0028_u1_u003b_u1_u003b((&param_3), (&param_4));
    height = _e62;
    let _e63 = columns_2;
    let _e64 = (*size_2);
    margin = (2048u - (_e63 * _e64));
    let _e67 = (*lane);
    j = _e67;
    loop {
        let _e68 = j;
        let _e69 = margin;
        let _e70 = height;
        if (_e68 < (_e69 * _e70)) {
            let _e73 = columns_2;
            let _e74 = (*size_2);
            let _e76 = j;
            let _e77 = margin;
            let _e82 = (*row_1);
            let _e83 = j;
            let _e84 = margin;
            textureStore(result, vec2<i32>(bitcast<i32>(((_e73 * _e74) + (_e76 % max(1u, _e77)))), bitcast<i32>((_e82 + (_e83 / max(1u, _e84))))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e90 = (*lanes);
            let _e91 = j;
            j = (_e91 + _e90);
        }
    }
    let _e93 = (*size_2);
    let _e94 = (*size_2);
    area = (_e93 * _e94);
    let _e96 = (*lane);
    j_1 = _e96;
    loop {
        let _e97 = j_1;
        let _e98 = height;
        let _e99 = (*size_2);
        let _e101 = columns_2;
        let _e103 = (*probes_1);
        let _e105 = area;
        if (_e97 < ((((_e98 / _e99) * _e101) - _e103) * _e105)) {
            let _e108 = (*probes_1);
            let _e109 = j_1;
            let _e110 = area;
            param_5 = (_e108 + (_e109 / _e110));
            let _e113 = (*row_1);
            param_6 = _e113;
            let _e114 = (*size_2);
            param_7 = _e114;
            let _e115 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_5), (&param_6), (&param_7));
            let _e116 = j_1;
            let _e117 = (*size_2);
            let _e120 = j_1;
            let _e121 = (*size_2);
            let _e123 = (*size_2);
            textureStore(result, (_e115 + vec2<i32>(bitcast<i32>((_e116 % _e117)), bitcast<i32>(((_e120 / _e121) % _e123)))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e128 = (*lanes);
            let _e129 = j_1;
            j_1 = (_e129 + _e128);
        }
    }
    return;
}

fn storeLinear_u0028_u1_u003b_vf4_u003b(at: ptr<function, u32>, value: ptr<function, vec4<f32>>) {
    let _e44 = (*at);
    let _e47 = (*at);
    let _e51 = (*value);
    textureStore(result, vec2<i32>(bitcast<i32>((_e44 % 2048u)), bitcast<i32>((_e47 / 2048u))), clamp(_e51, vec4(-65504f), vec4(65504f)));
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
    var size_3: vec2<i32>;
    var mismatch: u32;
    var y: u32;
    var x: u32;
    var lane_1: u32;
    var lanes_1: u32;
    var j_2: u32;
    var param_12: u32;
    var param_13: vec4<f32>;
    var param_14: u32;
    var param_15: u32;
    var param_16: u32;
    var param_17: u32;
    var param_18: u32;
    var param_19: u32;
    var param_20: u32;
    var param_21: u32;
    var param_22: u32;
    var param_23: u32;
    var level_5: u32;
    var p_1: u32;
    var s_2: vec3<u32>;
    var src: u32;
    var param_24: vec3<u32>;
    var param_25: u32;
    var stepM_1: vec4<f32>;
    var param_26: u32;
    var param_27: u32;
    var param_28: u32;
    var param_29: u32;
    var param_30: vec4<f32>;
    var info: vec4<f32>;
    var param_31: u32;
    var param_32: vec4<f32>;
    var activeProbe: bool;
    var light: vec4<f32>;
    var local_4: vec4<f32>;
    var param_33: u32;
    var param_34: u32;
    var param_35: u32;
    var c: u32;
    var i: u32;
    var value_1: vec4<f32>;
    var local_5: vec4<f32>;
    var history: vec4<f32>;
    var texel: u32;
    var param_36: u32;
    var param_37: u32;
    var param_38: u32;

    let _e106 = gl_WorkGroupIDArg[0u];
    group = _e106;
    let _e107 = gl_LocalInvocationIndex_1;
    bin = _e107;
    let _e110 = unnamed.frame[3u];
    levels = clamp(_e110, 1u, 2u);
    let _e112 = levelSize_u0028_();
    count = _e112;
    let _e113 = count;
    let _e114 = levels;
    probes_2 = (_e113 * _e114);
    let _e116 = levels;
    let _e118 = probes_2;
    end = ((16u * _e116) + _e118);
    let _e120 = end;
    lightRow = (((_e120 + 2048u) - 1u) / 2048u);
    let _e124 = lightRow;
    let _e125 = probes_2;
    param_8 = _e125;
    param_9 = 8u;
    let _e126 = tileHeight_u0028_u1_u003b_u1_u003b((&param_8), (&param_9));
    depthRow = (_e124 + _e126);
    let _e128 = depthRow;
    let _e129 = probes_2;
    param_10 = _e129;
    param_11 = 16u;
    let _e130 = tileHeight_u0028_u1_u003b_u1_u003b((&param_10), (&param_11));
    row_2 = (_e128 + _e130);
    let _e132 = row_2;
    height_1 = _e132;
    let _e133 = textureDimensions(result);
    size_3 = vec2<i32>(_e133);
    let _e135 = probes_2;
    let _e137 = gl_NumWorkGroupsArg[0u];
    let _e140 = size_3[0u];
    let _e145 = size_3[1u];
    let _e147 = height_1;
    let _e150 = probes_2;
    mismatch = ((((_e135 ^ _e137) | (bitcast<u32>(_e140) ^ 2048u)) | (bitcast<u32>(_e145) ^ _e147)) | select(0u, 1u, (_e150 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u))));
    let _e159 = mismatch;
    if (_e159 != 0u) {
        let _e161 = group;
        y = _e161;
        loop {
            let _e162 = y;
            let _e164 = size_3[1u];
            if (_e162 < bitcast<u32>(_e164)) {
                let _e167 = bin;
                x = _e167;
                loop {
                    let _e168 = x;
                    let _e170 = size_3[0u];
                    if (_e168 < bitcast<u32>(_e170)) {
                        let _e173 = x;
                        let _e175 = y;
                        textureStore(result, vec2<i32>(bitcast<i32>(_e173), bitcast<i32>(_e175)), vec4<f32>(0f, 0f, 0f, 0f));
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e178 = x;
                        x = (_e178 + 64u);
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e181 = gl_NumWorkGroupsArg[0u];
                let _e182 = y;
                y = (_e182 + _e181);
            }
        }
        return;
    }
    let _e184 = group;
    let _e186 = bin;
    lane_1 = ((_e184 * 64u) + _e186);
    let _e188 = probes_2;
    lanes_1 = (_e188 * 64u);
    let _e190 = lane_1;
    j_2 = _e190;
    loop {
        let _e191 = j_2;
        let _e192 = lightRow;
        let _e194 = end;
        if (_e191 < ((_e192 * 2048u) - _e194)) {
            let _e197 = end;
            let _e198 = j_2;
            param_12 = (_e197 + _e198);
            param_13 = vec4<f32>(0f, 0f, 0f, 0f);
            storeLinear_u0028_u1_u003b_vf4_u003b((&param_12), (&param_13));
            continue;
        } else {
            break;
        }
        continuing {
            let _e200 = lanes_1;
            let _e201 = j_2;
            j_2 = (_e201 + _e200);
        }
    }
    let _e203 = probes_2;
    param_14 = _e203;
    let _e204 = lightRow;
    param_15 = _e204;
    param_16 = 8u;
    let _e205 = lane_1;
    param_17 = _e205;
    let _e206 = lanes_1;
    param_18 = _e206;
    padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_14), (&param_15), (&param_16), (&param_17), (&param_18));
    let _e207 = probes_2;
    param_19 = _e207;
    let _e208 = depthRow;
    param_20 = _e208;
    param_21 = 16u;
    let _e209 = lane_1;
    param_22 = _e209;
    let _e210 = lanes_1;
    param_23 = _e210;
    padding_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_u1_u003b((&param_19), (&param_20), (&param_21), (&param_22), (&param_23));
    let _e211 = group;
    let _e212 = count;
    level_5 = (_e211 / _e212);
    let _e214 = group;
    let _e215 = count;
    p_1 = (_e214 % _e215);
    let _e217 = gridSize_u0028_();
    s_2 = _e217;
    let _e218 = p_1;
    let _e220 = s_2[0u];
    let _e222 = p_1;
    let _e224 = s_2[0u];
    let _e227 = s_2[1u];
    let _e229 = p_1;
    let _e231 = s_2[0u];
    let _e233 = s_2[1u];
    param_24 = vec3<u32>((_e218 % _e220), ((_e222 / _e224) % _e227), (_e229 / (_e231 * _e233)));
    let _e237 = level_5;
    param_25 = _e237;
    let _e238 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_24), (&param_25));
    src = (_e238 * 321u);
    let _e240 = level_5;
    param_26 = _e240;
    let _e241 = levelStep_u0028_u1_u003b((&param_26));
    stepM_1 = _e241;
    let _e242 = p_1;
    let _e244 = bin;
    if ((_e242 == 0u) && (_e244 < 16u)) {
        let _e247 = level_5;
        let _e249 = bin;
        let _e251 = bin;
        param_27 = _e251;
        let _e252 = level_5;
        param_28 = _e252;
        let _e253 = headerPixel_u0028_u1_u003b_u1_u003b((&param_27), (&param_28));
        param_29 = ((_e247 * 16u) + _e249);
        param_30 = _e253;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_29), (&param_30));
    }
    let _e254 = src;
    let _e258 = unnamed_1.atlas[(_e254 + 320u)];
    info = _e258;
    let _e259 = bin;
    if (_e259 == 0u) {
        let _e261 = stepM_1;
        let _e263 = info;
        let _e265 = (_e263.xyz / _e261.xyz);
        info[0u] = _e265.x;
        info[1u] = _e265.y;
        info[2u] = _e265.z;
        let _e272 = levels;
        let _e274 = group;
        param_31 = ((_e272 * 16u) + _e274);
        let _e276 = info;
        param_32 = _e276;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_31), (&param_32));
    }
    let _e278 = info[3u];
    activeProbe = (_e278 > 0f);
    let _e280 = activeProbe;
    if _e280 {
        let _e281 = src;
        let _e282 = bin;
        let _e286 = unnamed_1.atlas[(_e281 + _e282)];
        local_4 = _e286;
    } else {
        local_4 = vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e287 = local_4;
    light = _e287;
    let _e288 = group;
    param_33 = _e288;
    let _e289 = lightRow;
    param_34 = _e289;
    param_35 = 8u;
    let _e290 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_33), (&param_34), (&param_35));
    let _e291 = bin;
    let _e294 = bin;
    let _e299 = light;
    textureStore(result, (_e290 + vec2<i32>(bitcast<i32>((_e291 % 8u)), bitcast<i32>((_e294 / 8u)))), clamp(_e299, vec4(-65504f), vec4(65504f)));
    c = 0u;
    loop {
        let _e303 = c;
        if (_e303 < 4u) {
            let _e305 = bin;
            let _e307 = c;
            i = ((64u + _e305) + (64u * _e307));
            let _e310 = activeProbe;
            if _e310 {
                let _e311 = src;
                let _e312 = i;
                let _e316 = unnamed_1.atlas[(_e311 + _e312)];
                local_5 = _e316;
            } else {
                local_5 = vec4<f32>(0f, 0f, 0f, 0f);
            }
            let _e317 = local_5;
            value_1 = _e317;
            let _e318 = c;
            let _e320 = value_1[3u];
            history[_e318] = _e320;
            let _e323 = stepM_1[3u];
            let _e325 = stepM_1[3u];
            let _e327 = stepM_1[3u];
            let _e330 = value_1;
            let _e332 = (_e330.xy / vec2<f32>(_e323, (_e325 * _e327)));
            value_1[0u] = _e332.x;
            value_1[1u] = _e332.y;
            let _e337 = i;
            texel = (_e337 - 64u);
            let _e339 = group;
            param_36 = _e339;
            let _e340 = depthRow;
            param_37 = _e340;
            param_38 = 16u;
            let _e341 = tileOrigin_u0028_u1_u003b_u1_u003b_u1_u003b((&param_36), (&param_37), (&param_38));
            let _e342 = texel;
            let _e345 = texel;
            let _e350 = value_1;
            textureStore(result, (_e341 + vec2<i32>(bitcast<i32>((_e342 % 16u)), bitcast<i32>((_e345 / 16u)))), clamp(_e350, vec4(-65504f), vec4(65504f)));
            continue;
        } else {
            break;
        }
        continuing {
            let _e354 = c;
            c = (_e354 + bitcast<u32>(1i));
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
