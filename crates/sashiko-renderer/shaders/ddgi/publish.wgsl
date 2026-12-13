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
var<private> gl_GlobalInvocationID_1: vec3<u32>;
@group(0) @binding(2)
var result: texture_storage_2d<rgba16float,write>;
@group(0) @binding(0)
var<storage> unnamed_1: History;
var<workgroup> ddgiDecision: u32;

fn gridSize_u0028_() -> vec3<u32> {
    let _e38 = unnamed.counts;
    return clamp(_e38.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e38 = gridSize_u0028_();
    s = _e38;
    let _e40 = s[0u];
    let _e42 = s[1u];
    let _e45 = s[2u];
    return ((_e40 * _e42) * _e45);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local: vec4<u32>;

    let _e39 = (*level);
    if (_e39 == 0u) {
        let _e42 = unnamed.nearRing;
        local = _e42;
    } else {
        let _e44 = unnamed.farRing;
        local = _e44;
    }
    let _e45 = local;
    let _e47 = gridSize_u0028_();
    return (_e45.xyz % _e47);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_1: vec3<u32>;
    var p: vec3<u32>;
    var param: u32;

    let _e42 = gridSize_u0028_();
    s_1 = _e42;
    let _e45 = unnamed.frame[3u];
    if (_e45 == 0u) {
        let _e48 = (*logical)[0u];
        let _e50 = s_1[0u];
        let _e52 = (*logical)[1u];
        let _e54 = s_1[1u];
        let _e56 = (*logical)[2u];
        return (_e48 + (_e50 * (_e52 + (_e54 * _e56))));
    }
    let _e61 = (*logical);
    let _e62 = (*level_1);
    param = _e62;
    let _e63 = ring_u0028_u1_u003b((&param));
    let _e65 = s_1;
    p = ((_e61 + _e63) % _e65);
    let _e67 = (*level_1);
    let _e68 = levelSize_u0028_();
    let _e71 = p[0u];
    let _e74 = s_1[0u];
    let _e76 = p[1u];
    let _e78 = s_1[1u];
    let _e80 = p[2u];
    return (((_e67 * _e68) + _e71) + (_e74 * (_e76 + (_e78 * _e80))));
}

fn levelStep_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_1: vec4<f32>;

    let _e39 = (*level_2);
    if (_e39 == 0u) {
        let _e42 = unnamed.stepLimit;
        local_1 = _e42;
    } else {
        let _e44 = unnamed.farStepLimit;
        local_1 = _e44;
    }
    let _e45 = local_1;
    return _e45;
}

fn levelOrigin_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec4<f32> {
    var local_2: vec4<f32>;

    let _e39 = (*level_3);
    if (_e39 == 0u) {
        let _e42 = unnamed.originBias;
        local_2 = _e42;
    } else {
        let _e44 = unnamed.farOriginBias;
        local_2 = _e44;
    }
    let _e45 = local_2;
    return _e45;
}

fn headerPixel_u0028_u1_u003b_u1_u003b(index: ptr<function, u32>, level_4: ptr<function, u32>) -> vec4<f32> {
    var flags: u32;
    var origin: vec4<f32>;
    var param_1: u32;
    var stepM: vec4<f32>;
    var param_2: u32;
    var header: vec4<f32>;
    var local_3: vec4<f32>;
    var bits: u32;

    let _e47 = (*index);
    if (_e47 == 0u) {
        let _e51 = unnamed.frame[3u];
        let _e55 = unnamed.frame[1u];
        flags = (clamp(_e51, 1u, 2u) + select(0u, 2u, (_e55 != 0u)));
        let _e59 = gridSize_u0028_();
        let _e60 = vec3<f32>(_e59);
        let _e61 = flags;
        return vec4<f32>(_e60.x, _e60.y, _e60.z, f32(_e61));
    }
    let _e67 = (*index);
    if (_e67 > 8u) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e69 = (*level_4);
    param_1 = _e69;
    let _e70 = levelOrigin_u0028_u1_u003b((&param_1));
    origin = _e70;
    let _e71 = (*level_4);
    param_2 = _e71;
    let _e72 = levelStep_u0028_u1_u003b((&param_2));
    stepM = _e72;
    let _e73 = (*index);
    if (_e73 <= 4u) {
        let _e75 = origin;
        let _e76 = _e75.xyz;
        let _e78 = stepM[0u];
        local_3 = vec4<f32>(_e76.x, _e76.y, _e76.z, _e78);
    } else {
        let _e83 = stepM;
        let _e84 = _e83.yz;
        let _e86 = origin[3u];
        let _e88 = stepM[3u];
        local_3 = vec4<f32>(_e84.x, _e84.y, _e86, _e88);
    }
    let _e92 = local_3;
    header = _e92;
    let _e93 = (*index);
    let _e97 = header[((_e93 - 1u) % 4u)];
    bits = bitcast<u32>(_e97);
    let _e99 = bits;
    return vec4<f32>(((vec4(_e99) >> bitcast<vec4<u32>>(vec4<u32>(0u, 8u, 16u, 24u))) & vec4(255u)));
}

fn main_1() {
    var pixel: vec2<i32>;
    var size: vec2<i32>;
    var index_1: u32;
    var stride: u32;
    var level_5: u32;
    var value: vec4<f32>;
    var param_3: u32;
    var param_4: u32;
    var stepM_1: vec4<f32>;
    var param_5: u32;
    var q: u32;
    var p_1: u32;
    var item: u32;
    var s_2: vec3<u32>;
    var slot: u32;
    var param_6: vec3<u32>;
    var param_7: u32;
    var src: u32;

    let _e55 = gl_GlobalInvocationID_1;
    pixel = bitcast<vec2<i32>>(_e55.xy);
    let _e58 = textureDimensions(result);
    size = vec2<i32>(_e58);
    let _e60 = pixel;
    let _e61 = size;
    if any((_e60 >= _e61)) {
        return;
    }
    let _e65 = pixel[1u];
    let _e68 = size[0u];
    let _e72 = pixel[0u];
    index_1 = ((bitcast<u32>(_e65) * bitcast<u32>(_e68)) + bitcast<u32>(_e72));
    let _e75 = levelSize_u0028_();
    stride = (16u + (321u * _e75));
    let _e78 = index_1;
    let _e79 = stride;
    level_5 = (_e78 / _e79);
    let _e81 = stride;
    let _e82 = index_1;
    index_1 = (_e82 % _e81);
    value = vec4<f32>(0f, 0f, 0f, 0f);
    let _e84 = level_5;
    let _e87 = unnamed.frame[3u];
    if (_e84 < clamp(_e87, 1u, 2u)) {
        let _e90 = index_1;
        if (_e90 < 16u) {
            let _e92 = index_1;
            param_3 = _e92;
            let _e93 = level_5;
            param_4 = _e93;
            let _e94 = headerPixel_u0028_u1_u003b_u1_u003b((&param_3), (&param_4));
            value = _e94;
        } else {
            let _e95 = level_5;
            param_5 = _e95;
            let _e96 = levelStep_u0028_u1_u003b((&param_5));
            stepM_1 = _e96;
            let _e97 = index_1;
            q = (_e97 - 16u);
            let _e99 = q;
            p_1 = (_e99 / 321u);
            let _e101 = q;
            item = (_e101 % 321u);
            let _e103 = gridSize_u0028_();
            s_2 = _e103;
            let _e104 = p_1;
            let _e106 = s_2[0u];
            let _e108 = p_1;
            let _e110 = s_2[0u];
            let _e113 = s_2[1u];
            let _e115 = p_1;
            let _e117 = s_2[0u];
            let _e119 = s_2[1u];
            param_6 = vec3<u32>((_e104 % _e106), ((_e108 / _e110) % _e113), (_e115 / (_e117 * _e119)));
            let _e123 = level_5;
            param_7 = _e123;
            let _e124 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_6), (&param_7));
            slot = _e124;
            let _e125 = slot;
            let _e127 = item;
            src = ((_e125 * 321u) + _e127);
            let _e129 = src;
            if (_e129 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas))))) {
                let _e135 = src;
                let _e138 = unnamed_1.atlas[_e135];
                value = _e138;
                let _e139 = item;
                let _e141 = item;
                if ((_e139 >= 64u) && (_e141 < 320u)) {
                    let _e145 = stepM_1[3u];
                    let _e147 = stepM_1[3u];
                    let _e149 = stepM_1[3u];
                    let _e152 = value;
                    let _e154 = (_e152.xy / vec2<f32>(_e145, (_e147 * _e149)));
                    value[0u] = _e154.x;
                    value[1u] = _e154.y;
                }
                let _e159 = item;
                if (_e159 == 320u) {
                    let _e161 = stepM_1;
                    let _e163 = value;
                    let _e165 = (_e163.xyz / _e161.xyz);
                    value[0u] = _e165.x;
                    value[1u] = _e165.y;
                    value[2u] = _e165.z;
                }
            }
        }
    }
    let _e172 = pixel;
    let _e173 = value;
    textureStore(result, _e172, clamp(_e173, vec4(-65504f), vec4(65504f)));
    return;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
