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
    var phi_77_: bool;
    var phi_89_: bool;

    let _e54 = (*size);
    last = (_e54 + 1u);
    let _e57 = (*p)[0u];
    let _e58 = (_e57 == 0u);
    phi_77_ = _e58;
    if !(_e58) {
        let _e61 = (*p)[0u];
        let _e62 = last;
        phi_77_ = (_e61 == _e62);
    }
    let _e65 = phi_77_;
    xBorder = _e65;
    let _e67 = (*p)[1u];
    let _e68 = (_e67 == 0u);
    phi_89_ = _e68;
    if !(_e68) {
        let _e71 = (*p)[1u];
        let _e72 = last;
        phi_89_ = (_e71 == _e72);
    }
    let _e75 = phi_89_;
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
        return vec4<f32>(_e74.x, _e74.y, _e74.z, f32(_e75));
    }
    let _e81 = (*index);
    if (_e81 > 8u) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e83 = (*level_2);
    param = _e83;
    let _e84 = levelOrigin_u0028_u1_u003b((&param));
    origin = _e84;
    let _e85 = (*level_2);
    param_1 = _e85;
    let _e86 = levelStep_u0028_u1_u003b((&param_1));
    stepM = _e86;
    let _e87 = (*index);
    if (_e87 <= 4u) {
        let _e89 = origin;
        let _e90 = _e89.xyz;
        let _e92 = stepM[0u];
        local_2 = vec4<f32>(_e90.x, _e90.y, _e90.z, _e92);
    } else {
        let _e97 = stepM;
        let _e98 = _e97.yz;
        let _e100 = origin[3u];
        let _e102 = stepM[3u];
        local_2 = vec4<f32>(_e98.x, _e98.y, _e100, _e102);
    }
    let _e106 = local_2;
    header = _e106;
    let _e107 = (*index);
    let _e111 = header[((_e107 - 1u) % 4u)];
    bits = bitcast<u32>(_e111);
    let _e113 = bits;
    return vec4<f32>(((vec4(_e113) >> bitcast<vec4<u32>>(vec4<u32>(0u, 8u, 16u, 24u))) & vec4(255u)));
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

fn tileOrigin_u0028_u1_u003b_u1_u003b(probe: ptr<function, u32>, row: ptr<function, u32>) -> vec2<i32> {
    let _e51 = (*probe);
    let _e55 = (*row);
    let _e56 = (*probe);
    return vec2<i32>(bitcast<i32>(((_e51 % 204u) * 10u)), bitcast<i32>((_e55 + ((_e56 / 204u) * 10u))));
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
    var probes: u32;
    var stride: u32;
    var row_1: u32;
    var rows: u32;
    var size_1: vec2<i32>;
    var mismatch: u32;
    var y: u32;
    var x: u32;
    var lane: u32;
    var lanes: u32;
    var j: u32;
    var param_3: u32;
    var param_4: vec4<f32>;
    var j_1: u32;
    var j_2: u32;
    var param_5: u32;
    var param_6: u32;
    var level_5: u32;
    var p_2: u32;
    var s_2: vec3<u32>;
    var src: u32;
    var param_7: vec3<u32>;
    var param_8: u32;
    var dest: u32;
    var stepM_1: vec4<f32>;
    var param_9: u32;
    var param_10: u32;
    var param_11: u32;
    var param_12: u32;
    var param_13: vec4<f32>;
    var info: vec4<f32>;
    var param_14: u32;
    var param_15: vec4<f32>;
    var activeProbe: bool;
    var local_4: vec4<f32>;
    var param_16: u32;
    var param_17: vec4<f32>;
    var c: u32;
    var i: u32;
    var value_1: vec4<f32>;
    var local_5: vec4<f32>;
    var history: vec4<f32>;
    var param_18: u32;
    var param_19: vec4<f32>;
    var local_6: vec4<f32>;
    var i_1: u32;
    var offset: vec2<u32>;
    var folded: u32;
    var param_20: vec2<u32>;
    var param_21: u32;
    var sampleIndex: u32;
    var param_22: u32;
    var param_23: u32;

    let _e107 = gl_WorkGroupIDArg[0u];
    group = _e107;
    let _e108 = gl_LocalInvocationIndex_1;
    bin = _e108;
    let _e111 = unnamed.frame[3u];
    levels = clamp(_e111, 1u, 2u);
    let _e113 = levelSize_u0028_();
    count = _e113;
    let _e114 = count;
    let _e115 = levels;
    probes = (_e114 * _e115);
    let _e117 = count;
    stride = (16u + (321u * _e117));
    let _e120 = levels;
    let _e121 = stride;
    row_1 = ((((_e120 * _e121) + 2048u) - 1u) / 2048u);
    let _e126 = probes;
    rows = (((_e126 + 204u) - 1u) / 204u);
    let _e130 = textureDimensions(result);
    size_1 = vec2<i32>(_e130);
    let _e132 = probes;
    let _e134 = gl_NumWorkGroupsArg[0u];
    let _e137 = size_1[0u];
    let _e142 = size_1[1u];
    let _e144 = row_1;
    let _e145 = rows;
    let _e150 = probes;
    mismatch = ((((_e132 ^ _e134) | (bitcast<u32>(_e137) ^ 2048u)) | (bitcast<u32>(_e142) ^ (_e144 + (_e145 * 10u)))) | select(0u, 1u, (_e150 > (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u))));
    let _e159 = mismatch;
    if (_e159 != 0u) {
        let _e161 = group;
        y = _e161;
        loop {
            let _e162 = y;
            let _e164 = size_1[1u];
            if (_e162 < bitcast<u32>(_e164)) {
                let _e167 = bin;
                x = _e167;
                loop {
                    let _e168 = x;
                    let _e170 = size_1[0u];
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
    lane = ((_e184 * 64u) + _e186);
    let _e188 = probes;
    lanes = (_e188 * 64u);
    let _e190 = lane;
    j = _e190;
    loop {
        let _e191 = j;
        let _e192 = row_1;
        let _e194 = levels;
        let _e195 = stride;
        if (_e191 < ((_e192 * 2048u) - (_e194 * _e195))) {
            let _e199 = levels;
            let _e200 = stride;
            let _e202 = j;
            param_3 = ((_e199 * _e200) + _e202);
            param_4 = vec4<f32>(0f, 0f, 0f, 0f);
            storeLinear_u0028_u1_u003b_vf4_u003b((&param_3), (&param_4));
            continue;
        } else {
            break;
        }
        continuing {
            let _e204 = lanes;
            let _e205 = j;
            j = (_e205 + _e204);
        }
    }
    let _e207 = lane;
    j_1 = _e207;
    loop {
        let _e208 = j_1;
        let _e209 = rows;
        if (_e208 < ((8u * _e209) * 10u)) {
            let _e213 = j_1;
            let _e217 = row_1;
            let _e218 = j_1;
            textureStore(result, vec2<i32>(bitcast<i32>((2040u + (_e213 % 8u))), bitcast<i32>((_e217 + (_e218 / 8u)))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e223 = lanes;
            let _e224 = j_1;
            j_1 = (_e224 + _e223);
        }
    }
    let _e226 = lane;
    j_2 = _e226;
    loop {
        let _e227 = j_2;
        let _e228 = rows;
        let _e230 = probes;
        if (_e227 < (((_e228 * 204u) - _e230) * 100u)) {
            let _e234 = probes;
            let _e235 = j_2;
            param_5 = (_e234 + (_e235 / 100u));
            let _e238 = row_1;
            param_6 = _e238;
            let _e239 = tileOrigin_u0028_u1_u003b_u1_u003b((&param_5), (&param_6));
            let _e240 = j_2;
            let _e243 = j_2;
            textureStore(result, (_e239 + vec2<i32>(bitcast<i32>((_e240 % 10u)), bitcast<i32>(((_e243 / 10u) % 10u)))), vec4<f32>(0f, 0f, 0f, 0f));
            continue;
        } else {
            break;
        }
        continuing {
            let _e249 = lanes;
            let _e250 = j_2;
            j_2 = (_e250 + _e249);
        }
    }
    let _e252 = group;
    let _e253 = count;
    level_5 = (_e252 / _e253);
    let _e255 = group;
    let _e256 = count;
    p_2 = (_e255 % _e256);
    let _e258 = gridSize_u0028_();
    s_2 = _e258;
    let _e259 = p_2;
    let _e261 = s_2[0u];
    let _e263 = p_2;
    let _e265 = s_2[0u];
    let _e268 = s_2[1u];
    let _e270 = p_2;
    let _e272 = s_2[0u];
    let _e274 = s_2[1u];
    param_7 = vec3<u32>((_e259 % _e261), ((_e263 / _e265) % _e268), (_e270 / (_e272 * _e274)));
    let _e278 = level_5;
    param_8 = _e278;
    let _e279 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_7), (&param_8));
    src = (_e279 * 321u);
    let _e281 = level_5;
    let _e282 = stride;
    let _e285 = p_2;
    dest = (((_e281 * _e282) + 16u) + (_e285 * 321u));
    let _e288 = level_5;
    param_9 = _e288;
    let _e289 = levelStep_u0028_u1_u003b((&param_9));
    stepM_1 = _e289;
    let _e290 = p_2;
    let _e292 = bin;
    if ((_e290 == 0u) && (_e292 < 16u)) {
        let _e295 = level_5;
        let _e296 = stride;
        let _e298 = bin;
        let _e300 = bin;
        param_10 = _e300;
        let _e301 = level_5;
        param_11 = _e301;
        let _e302 = headerPixel_u0028_u1_u003b_u1_u003b((&param_10), (&param_11));
        param_12 = ((_e295 * _e296) + _e298);
        param_13 = _e302;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_12), (&param_13));
    }
    let _e303 = src;
    let _e307 = unnamed_1.atlas[(_e303 + 320u)];
    info = _e307;
    let _e308 = bin;
    if (_e308 == 0u) {
        let _e310 = stepM_1;
        let _e312 = info;
        let _e314 = (_e312.xyz / _e310.xyz);
        info[0u] = _e314.x;
        info[1u] = _e314.y;
        info[2u] = _e314.z;
        let _e321 = dest;
        param_14 = (_e321 + 320u);
        let _e323 = info;
        param_15 = _e323;
        storeLinear_u0028_u1_u003b_vf4_u003b((&param_14), (&param_15));
    }
    let _e325 = info[3u];
    activeProbe = (_e325 > 0f);
    let _e327 = dest;
    let _e328 = bin;
    let _e330 = activeProbe;
    if _e330 {
        let _e331 = src;
        let _e332 = bin;
        let _e336 = unnamed_1.atlas[(_e331 + _e332)];
        local_4 = _e336;
    } else {
        local_4 = vec4<f32>(0f, 0f, 0f, 0f);
    }
    param_16 = (_e327 + _e328);
    let _e337 = local_4;
    param_17 = _e337;
    storeLinear_u0028_u1_u003b_vf4_u003b((&param_16), (&param_17));
    c = 0u;
    loop {
        let _e338 = c;
        if (_e338 < 4u) {
            let _e340 = bin;
            let _e342 = c;
            i = ((64u + _e340) + (64u * _e342));
            let _e345 = activeProbe;
            if _e345 {
                let _e346 = src;
                let _e347 = i;
                let _e351 = unnamed_1.atlas[(_e346 + _e347)];
                local_5 = _e351;
            } else {
                local_5 = vec4<f32>(0f, 0f, 0f, 0f);
            }
            let _e352 = local_5;
            value_1 = _e352;
            let _e353 = c;
            let _e355 = value_1[3u];
            history[_e353] = _e355;
            let _e358 = stepM_1[3u];
            let _e360 = stepM_1[3u];
            let _e362 = stepM_1[3u];
            let _e365 = value_1;
            let _e367 = (_e365.xy / vec2<f32>(_e358, (_e360 * _e362)));
            value_1[0u] = _e367.x;
            value_1[1u] = _e367.y;
            let _e372 = dest;
            let _e373 = i;
            param_18 = (_e372 + _e373);
            let _e375 = value_1;
            param_19 = _e375;
            storeLinear_u0028_u1_u003b_vf4_u003b((&param_18), (&param_19));
            continue;
        } else {
            break;
        }
        continuing {
            let _e376 = c;
            c = (_e376 + bitcast<u32>(1i));
        }
    }
    let _e379 = bin;
    let _e381 = history[3u];
    if (_e381 > 0.00000001f) {
        let _e383 = history;
        let _e386 = history[3u];
        let _e391 = clamp((_e383.xyz / vec3(_e386)), vec3(0f), vec3(65504f));
        local_6 = vec4<f32>(_e391.x, _e391.y, _e391.z, 1f);
    } else {
        local_6 = vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e396 = local_6;
    radiance[_e379] = _e396;
    workgroupBarrier();
    let _e398 = bin;
    i_1 = _e398;
    loop {
        let _e399 = i_1;
        if (_e399 < 100u) {
            let _e401 = i_1;
            let _e403 = i_1;
            offset = vec2<u32>((_e401 % 10u), (_e403 / 10u));
            let _e406 = offset;
            param_20 = _e406;
            param_21 = 8u;
            let _e407 = foldedIndex_u0028_vu2_u003b_u1_u003b((&param_20), (&param_21));
            folded = _e407;
            let _e408 = folded;
            let _e412 = folded;
            sampleIndex = (((((_e408 / 10u) - 1u) * 8u) + (_e412 % 10u)) - 1u);
            let _e416 = group;
            param_22 = _e416;
            let _e417 = row_1;
            param_23 = _e417;
            let _e418 = tileOrigin_u0028_u1_u003b_u1_u003b((&param_22), (&param_23));
            let _e419 = offset;
            let _e422 = sampleIndex;
            let _e424 = radiance[_e422];
            textureStore(result, (_e418 + bitcast<vec2<i32>>(_e419)), _e424);
            continue;
        } else {
            break;
        }
        continuing {
            let _e425 = i_1;
            i_1 = (_e425 + 64u);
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
