struct type_u002e_ByteAddressBuffer {
    member: array<u32>,
}

struct type_u002e_ConstantBuffer_u002e_CameraData {
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    light_direction: vec4<f32>,
    light_color: vec4<f32>,
    environment: vec4<f32>,
    shadow_view_projection: array<mat4x4<f32>, 4>,
    shadow_splits: vec4<f32>,
    shadow_texel_world: vec4<f32>,
    shadow_depth_scale: vec4<f32>,
    camera_forward_blend: vec4<f32>,
    shadow_bias: vec4<f32>,
}

struct type_u002e_ConstantBuffer_u002e_Parameters {
    first_transform: u32,
    slot: u32,
}

struct VertexOutput {
    @location(0) member: vec3<f32>,
    @location(1) member_1: vec3<f32>,
    @location(2) member_2: vec4<f32>,
    @location(3) member_3: vec2<f32>,
    @location(4) @interpolate(flat) member_4: u32,
    @location(5) member_5: vec2<f32>,
    @location(6) @interpolate(flat) member_6: u32,
    @builtin(position) member_7: vec4<f32>,
}

@group(0) @binding(4)
var<storage> transform_table: type_u002e_ByteAddressBuffer;
@group(0) @binding(0)
var<uniform> camera: type_u002e_ConstantBuffer_u002e_CameraData;
@group(0) @binding(255) var<uniform> parameters: type_u002e_ConstantBuffer_u002e_Parameters;
var<private> in_u002e_var_u002e_TEXCOORD0_1: vec3<f32>;
var<private> in_u002e_var_u002e_TEXCOORD1_1: vec3<f32>;
var<private> in_u002e_var_u002e_TEXCOORD2_1: vec4<f32>;
var<private> in_u002e_var_u002e_TEXCOORD3_1: vec2<f32>;
var<private> in_u002e_var_u002e_TEXCOORD4_1: vec3<f32>;
var<private> global: u32;
var<private> out_u002e_var_u002e_TEXCOORD0_: vec3<f32>;
var<private> out_u002e_var_u002e_TEXCOORD1_: vec3<f32>;
var<private> out_u002e_var_u002e_TEXCOORD2_: vec4<f32>;
var<private> out_u002e_var_u002e_TEXCOORD3_: vec2<f32>;
var<private> out_u002e_var_u002e_TEXCOORD4_: u32;
var<private> out_u002e_var_u002e_TEXCOORD5_: vec2<f32>;
var<private> out_u002e_var_u002e_TEXCOORD6_: u32;
var<private> global_1: vec4<f32> = vec4<f32>(0f, 0f, 0f, 1f);

fn main_1() {
    var phi_252_: vec2<f32>;
    var phi_253_: vec2<f32>;
    var phi_254_: vec2<f32>;
    var phi_255_: vec3<f32>;
    var phi_316_: bool;
    var phi_324_: bool;
    var phi_325_: bool;
    var phi_332_: i32;
    var phi_360_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_381_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_402_: vec3<f32>;
    var phi_404_: vec4<f32>;
    var phi_405_: vec4<f32>;
    var phi_406_: vec4<f32>;
    var phi_437_: f32;
    var phi_470_: bool;
    var phi_478_: bool;
    var phi_479_: bool;
    var phi_486_: i32;
    var phi_514_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_535_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_556_: vec3<f32>;
    var phi_558_: vec4<f32>;
    var phi_559_: vec4<f32>;
    var phi_560_: vec4<f32>;

    let _e56 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e57 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e58 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e59 = in_u002e_var_u002e_TEXCOORD4_1;
    let _e60 = global;
    let _e62 = parameters.first_transform;
    let _e63 = min(_e62, 1023u);
    let _e67 = ((_e63 + min(_e60, (1023u - _e63))) * 96u);
    let _e69 = (_e67 >> bitcast<u32>(2u));
    let _e72 = transform_table.member[_e69];
    let _e76 = transform_table.member[(_e69 + 1u)];
    let _e80 = transform_table.member[(_e69 + 2u)];
    let _e84 = transform_table.member[(_e69 + 3u)];
    let _e86 = bitcast<vec4<f32>>(vec4<u32>(_e72, _e76, _e80, _e84));
    let _e89 = ((_e67 + 16u) >> bitcast<u32>(2u));
    let _e92 = transform_table.member[_e89];
    let _e96 = transform_table.member[(_e89 + 1u)];
    let _e100 = transform_table.member[(_e89 + 2u)];
    let _e104 = transform_table.member[(_e89 + 3u)];
    let _e106 = bitcast<vec4<f32>>(vec4<u32>(_e92, _e96, _e100, _e104));
    let _e109 = ((_e67 + 32u) >> bitcast<u32>(2u));
    let _e112 = transform_table.member[_e109];
    let _e116 = transform_table.member[(_e109 + 1u)];
    let _e120 = transform_table.member[(_e109 + 2u)];
    let _e124 = transform_table.member[(_e109 + 3u)];
    let _e126 = bitcast<vec4<f32>>(vec4<u32>(_e112, _e116, _e120, _e124));
    let _e129 = ((_e67 + 48u) >> bitcast<u32>(2u));
    let _e132 = transform_table.member[_e129];
    let _e136 = transform_table.member[(_e129 + 1u)];
    let _e140 = transform_table.member[(_e129 + 2u)];
    let _e144 = transform_table.member[(_e129 + 3u)];
    let _e146 = bitcast<vec4<f32>>(vec4<u32>(_e132, _e136, _e140, _e144));
    let _e149 = ((_e67 + 64u) >> bitcast<u32>(2u));
    let _e152 = transform_table.member[_e149];
    let _e156 = transform_table.member[(_e149 + 1u)];
    let _e160 = transform_table.member[(_e149 + 2u)];
    let _e164 = transform_table.member[(_e149 + 3u)];
    let _e166 = bitcast<vec4<f32>>(vec4<u32>(_e152, _e156, _e160, _e164));
    let _e169 = ((_e67 + 80u) >> bitcast<u32>(2u));
    let _e172 = transform_table.member[_e169];
    let _e176 = transform_table.member[(_e169 + 1u)];
    let _e180 = transform_table.member[(_e169 + 2u)];
    let _e184 = transform_table.member[(_e169 + 3u)];
    let _e186 = bitcast<vec4<f32>>(vec4<u32>(_e172, _e176, _e180, _e184));
    if (_e186.w >= 1f) {
        let _e196 = vec3<f32>(_e56.x, mix(_e56.y, _e58.x, (_e186.w - 1f)), _e56.z);
        phi_254_ = (_e196.xz * _e58.y);
        phi_255_ = _e196;
    } else {
        phi_253_ = _e58;
        if (_e186.w < 0f) {
            let _e203 = u32(min(-(_e186.w), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e203 == 0u) {
                        phi_252_ = _e58;
                        break;
                    }
                    phi_252_ = ((_e58 + vec2<f32>(f32((_e203 & 15u)), f32(((_e203 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e203 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e221 = phi_252_;
            phi_253_ = _e221;
        }
        let _e223 = phi_253_;
        phi_254_ = _e223;
        phi_255_ = _e56;
    }
    let _e225 = phi_254_;
    let _e227 = phi_255_;
    let _e252 = ((((vec3<f32>(_e86.x, _e106.x, _e126.x) * _e227.x) + (vec3<f32>(_e86.y, _e106.y, _e126.y) * _e227.y)) + (vec3<f32>(_e86.z, _e106.z, _e126.z) * _e227.z)) + vec3<f32>(_e86.w, _e106.w, _e126.w));
    let _e254 = camera.view_projection;
    let _e268 = _e146.xyz;
    let _e269 = bitcast<vec3<u32>>(_e268);
    let _e270 = (_e269 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e276 = _e166.xyz;
    let _e277 = bitcast<vec3<u32>>(_e276);
    let _e278 = (_e277 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e284 = _e186.xyz;
    let _e285 = bitcast<vec3<u32>>(_e284);
    let _e286 = (_e285 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e293 = max(max(max(_e270.x, _e270.y), _e270.z), max(max(max(_e278.x, _e278.y), _e278.z), max(max(_e286.x, _e286.y), _e286.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_316_ = true;
            if (_e293 != 0u) {
                phi_316_ = (_e293 >= 2139095040u);
            }
            let _e298 = phi_316_;
            phi_325_ = true;
            if !(_e298) {
                phi_324_ = false;
                if (_e293 >= 841731191u) {
                    phi_324_ = (_e293 <= 1287568416u);
                }
                let _e303 = phi_324_;
                phi_325_ = _e303;
            }
            let _e305 = phi_325_;
            if _e305 {
                phi_332_ = 0i;
                break;
            }
            phi_332_ = clamp((127i - bitcast<i32>((_e293 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e312 = phi_332_;
    phi_404_ = _e146;
    phi_405_ = _e166;
    phi_406_ = _e186;
    if (_e312 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e319 = bitcast<f32>((bitcast<u32>((_e312 + 127i)) << bitcast<u32>(23u)));
                let _e320 = (_e268 * _e319);
                let _e321 = (_e312 <= 22i);
                local = _e319;
                local_1 = _e321;
                local_2 = _e319;
                local_3 = _e321;
                if _e321 {
                    phi_360_ = _e320;
                    break;
                }
                phi_360_ = select(_e320, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e269 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e312 - 22i)) << bitcast<u32>(23u))))) | (_e269 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e269 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e338 = phi_360_;
        switch bitcast<i32>(0u) {
            default: {
                let _e346 = local;
                let _e347 = (_e276 * _e346);
                let _e349 = local_1;
                if _e349 {
                    phi_381_ = _e347;
                    break;
                }
                phi_381_ = select(_e347, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e277 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e312 - 22i)) << bitcast<u32>(23u))))) | (_e277 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e277 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e366 = phi_381_;
        switch bitcast<i32>(0u) {
            default: {
                let _e374 = local_2;
                let _e375 = (_e284 * _e374);
                let _e377 = local_3;
                if _e377 {
                    phi_402_ = _e375;
                    break;
                }
                phi_402_ = select(_e375, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e285 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e312 - 22i)) << bitcast<u32>(23u))))) | (_e285 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e285 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e394 = phi_402_;
        phi_404_ = vec4<f32>(_e338.x, _e338.y, _e338.z, _e146.w);
        phi_405_ = vec4<f32>(_e366.x, _e366.y, _e366.z, _e166.w);
        phi_406_ = vec4<f32>(_e394.x, _e394.y, _e394.z, _e186.w);
    }
    let _e401 = phi_404_;
    let _e403 = phi_405_;
    let _e405 = phi_406_;
    let _e411 = in_u002e_var_u002e_TEXCOORD1_1[0i];
    let _e418 = in_u002e_var_u002e_TEXCOORD1_1[1i];
    let _e425 = in_u002e_var_u002e_TEXCOORD1_1[2i];
    let _e431 = select(0u, 1u, (_e146.w < 0f));
    if (_e431 != 0u) {
        let _e434 = in_u002e_var_u002e_TEXCOORD2_1[3i];
        phi_437_ = -(_e434);
    } else {
        let _e437 = in_u002e_var_u002e_TEXCOORD2_1[3i];
        phi_437_ = _e437;
    }
    let _e439 = phi_437_;
    let _e440 = _e86.xyz;
    let _e441 = bitcast<vec3<u32>>(_e440);
    let _e442 = (_e441 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e448 = _e106.xyz;
    let _e449 = bitcast<vec3<u32>>(_e448);
    let _e450 = (_e449 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e456 = _e126.xyz;
    let _e457 = bitcast<vec3<u32>>(_e456);
    let _e458 = (_e457 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e465 = max(max(max(_e442.x, _e442.y), _e442.z), max(max(max(_e450.x, _e450.y), _e450.z), max(max(_e458.x, _e458.y), _e458.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_470_ = true;
            if (_e465 != 0u) {
                phi_470_ = (_e465 >= 2139095040u);
            }
            let _e470 = phi_470_;
            phi_479_ = true;
            if !(_e470) {
                phi_478_ = false;
                if (_e465 >= 841731191u) {
                    phi_478_ = (_e465 <= 1287568416u);
                }
                let _e475 = phi_478_;
                phi_479_ = _e475;
            }
            let _e477 = phi_479_;
            if _e477 {
                phi_486_ = 0i;
                break;
            }
            phi_486_ = clamp((127i - bitcast<i32>((_e465 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e484 = phi_486_;
    phi_558_ = _e86;
    phi_559_ = _e106;
    phi_560_ = _e126;
    if (_e484 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e491 = bitcast<f32>((bitcast<u32>((_e484 + 127i)) << bitcast<u32>(23u)));
                let _e492 = (_e440 * _e491);
                let _e493 = (_e484 <= 22i);
                local_4 = _e491;
                local_5 = _e493;
                local_6 = _e491;
                local_7 = _e493;
                if _e493 {
                    phi_514_ = _e492;
                    break;
                }
                phi_514_ = select(_e492, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e441 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e484 - 22i)) << bitcast<u32>(23u))))) | (_e441 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e441 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e510 = phi_514_;
        switch bitcast<i32>(0u) {
            default: {
                let _e518 = local_4;
                let _e519 = (_e448 * _e518);
                let _e521 = local_5;
                if _e521 {
                    phi_535_ = _e519;
                    break;
                }
                phi_535_ = select(_e519, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e449 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e484 - 22i)) << bitcast<u32>(23u))))) | (_e449 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e449 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e538 = phi_535_;
        switch bitcast<i32>(0u) {
            default: {
                let _e546 = local_6;
                let _e547 = (_e456 * _e546);
                let _e549 = local_7;
                if _e549 {
                    phi_556_ = _e547;
                    break;
                }
                phi_556_ = select(_e547, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e457 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e484 - 22i)) << bitcast<u32>(23u))))) | (_e457 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e457 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e566 = phi_556_;
        phi_558_ = vec4<f32>(_e510.x, _e510.y, _e510.z, _e86.w);
        phi_559_ = vec4<f32>(_e538.x, _e538.y, _e538.z, _e106.w);
        phi_560_ = vec4<f32>(_e566.x, _e566.y, _e566.z, _e126.w);
    }
    let _e573 = phi_558_;
    let _e575 = phi_559_;
    let _e577 = phi_560_;
    let _e597 = (((vec3<f32>(_e573.x, _e575.x, _e577.x) * _e57.x) + (vec3<f32>(_e573.y, _e575.y, _e577.y) * _e57.y)) + (vec3<f32>(_e573.z, _e575.z, _e577.z) * _e57.z));
    let _e609 = parameters.slot;
    let _e611 = in_u002e_var_u002e_TEXCOORD4_1[2i];
    out_u002e_var_u002e_TEXCOORD0_ = _e252;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e401.x, _e403.x, _e405.x) * _e411) + (vec3<f32>(_e401.y, _e403.y, _e405.y) * _e418)) + (vec3<f32>(_e401.z, _e403.z, _e405.z) * _e425));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e597.x, _e597.y, _e597.z, _e439);
    out_u002e_var_u002e_TEXCOORD3_ = _e225;
    out_u002e_var_u002e_TEXCOORD4_ = (_e431 | (u32(_e166.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = _e59.xy;
    out_u002e_var_u002e_TEXCOORD6_ = (_e609 + u32(_e611));
    global_1 = ((((_e254[0] * _e252.x) + (_e254[1] * _e252.y)) + (_e254[2] * _e252.z)) + _e254[3]);
    return;
}

@vertex
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec3<f32>, @location(1) in_u002e_var_u002e_TEXCOORD1_: vec3<f32>, @location(2) in_u002e_var_u002e_TEXCOORD2_: vec4<f32>, @location(3) in_u002e_var_u002e_TEXCOORD3_: vec2<f32>, @location(4) in_u002e_var_u002e_TEXCOORD4_: vec3<f32>, @builtin(instance_index) param: u32) -> VertexOutput {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    in_u002e_var_u002e_TEXCOORD1_1 = in_u002e_var_u002e_TEXCOORD1_;
    in_u002e_var_u002e_TEXCOORD2_1 = in_u002e_var_u002e_TEXCOORD2_;
    in_u002e_var_u002e_TEXCOORD3_1 = in_u002e_var_u002e_TEXCOORD3_;
    in_u002e_var_u002e_TEXCOORD4_1 = in_u002e_var_u002e_TEXCOORD4_;
    global = param;
    main_1();
    let _e21 = global_1.y;
    global_1.y = -(_e21);
    let _e23 = out_u002e_var_u002e_TEXCOORD0_;
    let _e24 = out_u002e_var_u002e_TEXCOORD1_;
    let _e25 = out_u002e_var_u002e_TEXCOORD2_;
    let _e26 = out_u002e_var_u002e_TEXCOORD3_;
    let _e27 = out_u002e_var_u002e_TEXCOORD4_;
    let _e28 = out_u002e_var_u002e_TEXCOORD5_;
    let _e29 = out_u002e_var_u002e_TEXCOORD6_;
    let _e30 = global_1;
    return VertexOutput(_e23, _e24, _e25, _e26, _e27, _e28, _e29, _e30);
}
