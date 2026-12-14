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
    var phi_221_: vec2<f32>;
    var phi_222_: vec3<f32>;
    var phi_283_: bool;
    var phi_291_: bool;
    var phi_292_: bool;
    var phi_299_: i32;
    var phi_327_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_348_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_369_: vec3<f32>;
    var phi_371_: vec4<f32>;
    var phi_372_: vec4<f32>;
    var phi_373_: vec4<f32>;
    var phi_399_: f32;
    var phi_432_: bool;
    var phi_440_: bool;
    var phi_441_: bool;
    var phi_448_: i32;
    var phi_476_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_497_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_518_: vec3<f32>;
    var phi_520_: vec4<f32>;
    var phi_521_: vec4<f32>;
    var phi_522_: vec4<f32>;

    let _e50 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e51 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e52 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e53 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e54 = global;
    let _e56 = parameters.first_transform;
    let _e57 = min(_e56, 1023u);
    let _e61 = ((_e57 + min(_e54, (1023u - _e57))) * 96u);
    let _e63 = (_e61 >> bitcast<u32>(2u));
    let _e66 = transform_table.member[_e63];
    let _e70 = transform_table.member[(_e63 + 1u)];
    let _e74 = transform_table.member[(_e63 + 2u)];
    let _e78 = transform_table.member[(_e63 + 3u)];
    let _e80 = bitcast<vec4<f32>>(vec4<u32>(_e66, _e70, _e74, _e78));
    let _e83 = ((_e61 + 16u) >> bitcast<u32>(2u));
    let _e86 = transform_table.member[_e83];
    let _e90 = transform_table.member[(_e83 + 1u)];
    let _e94 = transform_table.member[(_e83 + 2u)];
    let _e98 = transform_table.member[(_e83 + 3u)];
    let _e100 = bitcast<vec4<f32>>(vec4<u32>(_e86, _e90, _e94, _e98));
    let _e103 = ((_e61 + 32u) >> bitcast<u32>(2u));
    let _e106 = transform_table.member[_e103];
    let _e110 = transform_table.member[(_e103 + 1u)];
    let _e114 = transform_table.member[(_e103 + 2u)];
    let _e118 = transform_table.member[(_e103 + 3u)];
    let _e120 = bitcast<vec4<f32>>(vec4<u32>(_e106, _e110, _e114, _e118));
    let _e123 = ((_e61 + 48u) >> bitcast<u32>(2u));
    let _e126 = transform_table.member[_e123];
    let _e130 = transform_table.member[(_e123 + 1u)];
    let _e134 = transform_table.member[(_e123 + 2u)];
    let _e138 = transform_table.member[(_e123 + 3u)];
    let _e140 = bitcast<vec4<f32>>(vec4<u32>(_e126, _e130, _e134, _e138));
    let _e143 = ((_e61 + 64u) >> bitcast<u32>(2u));
    let _e146 = transform_table.member[_e143];
    let _e150 = transform_table.member[(_e143 + 1u)];
    let _e154 = transform_table.member[(_e143 + 2u)];
    let _e158 = transform_table.member[(_e143 + 3u)];
    let _e160 = bitcast<vec4<f32>>(vec4<u32>(_e146, _e150, _e154, _e158));
    let _e163 = ((_e61 + 80u) >> bitcast<u32>(2u));
    let _e166 = transform_table.member[_e163];
    let _e170 = transform_table.member[(_e163 + 1u)];
    let _e174 = transform_table.member[(_e163 + 2u)];
    let _e178 = transform_table.member[(_e163 + 3u)];
    let _e180 = bitcast<vec4<f32>>(vec4<u32>(_e166, _e170, _e174, _e178));
    phi_221_ = _e53;
    phi_222_ = _e50;
    if (_e180.w >= 1f) {
        let _e190 = vec3<f32>(_e50.x, mix(_e50.y, _e53.x, (_e180.w - 1f)), _e50.z);
        phi_221_ = (_e190.xz * _e53.y);
        phi_222_ = _e190;
    }
    let _e195 = phi_221_;
    let _e197 = phi_222_;
    let _e222 = ((((vec3<f32>(_e80.x, _e100.x, _e120.x) * _e197.x) + (vec3<f32>(_e80.y, _e100.y, _e120.y) * _e197.y)) + (vec3<f32>(_e80.z, _e100.z, _e120.z) * _e197.z)) + vec3<f32>(_e80.w, _e100.w, _e120.w));
    let _e224 = camera.view_projection;
    let _e238 = _e140.xyz;
    let _e239 = bitcast<vec3<u32>>(_e238);
    let _e240 = (_e239 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e246 = _e160.xyz;
    let _e247 = bitcast<vec3<u32>>(_e246);
    let _e248 = (_e247 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e254 = _e180.xyz;
    let _e255 = bitcast<vec3<u32>>(_e254);
    let _e256 = (_e255 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e263 = max(max(max(_e240.x, _e240.y), _e240.z), max(max(max(_e248.x, _e248.y), _e248.z), max(max(_e256.x, _e256.y), _e256.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_283_ = true;
            if (_e263 != 0u) {
                phi_283_ = (_e263 >= 2139095040u);
            }
            let _e268 = phi_283_;
            phi_292_ = true;
            if !(_e268) {
                phi_291_ = false;
                if (_e263 >= 841731191u) {
                    phi_291_ = (_e263 <= 1287568416u);
                }
                let _e273 = phi_291_;
                phi_292_ = _e273;
            }
            let _e275 = phi_292_;
            if _e275 {
                phi_299_ = 0i;
                break;
            }
            phi_299_ = clamp((127i - bitcast<i32>((_e263 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e282 = phi_299_;
    phi_371_ = _e140;
    phi_372_ = _e160;
    phi_373_ = _e180;
    if (_e282 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e289 = bitcast<f32>((bitcast<u32>((_e282 + 127i)) << bitcast<u32>(23u)));
                let _e290 = (_e238 * _e289);
                let _e291 = (_e282 <= 22i);
                local = _e289;
                local_1 = _e291;
                local_2 = _e289;
                local_3 = _e291;
                if _e291 {
                    phi_327_ = _e290;
                    break;
                }
                phi_327_ = select(_e290, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e239 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e282 - 22i)) << bitcast<u32>(23u))))) | (_e239 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e239 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e308 = phi_327_;
        switch bitcast<i32>(0u) {
            default: {
                let _e316 = local;
                let _e317 = (_e246 * _e316);
                let _e319 = local_1;
                if _e319 {
                    phi_348_ = _e317;
                    break;
                }
                phi_348_ = select(_e317, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e247 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e282 - 22i)) << bitcast<u32>(23u))))) | (_e247 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e247 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e336 = phi_348_;
        switch bitcast<i32>(0u) {
            default: {
                let _e344 = local_2;
                let _e345 = (_e254 * _e344);
                let _e347 = local_3;
                if _e347 {
                    phi_369_ = _e345;
                    break;
                }
                phi_369_ = select(_e345, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e255 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e282 - 22i)) << bitcast<u32>(23u))))) | (_e255 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e255 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e364 = phi_369_;
        phi_371_ = vec4<f32>(_e308.x, _e308.y, _e308.z, _e140.w);
        phi_372_ = vec4<f32>(_e336.x, _e336.y, _e336.z, _e160.w);
        phi_373_ = vec4<f32>(_e364.x, _e364.y, _e364.z, _e180.w);
    }
    let _e371 = phi_371_;
    let _e373 = phi_372_;
    let _e375 = phi_373_;
    let _e398 = select(0u, 1u, (_e140.w < 0f));
    if (_e398 != 0u) {
        phi_399_ = -(_e52.w);
    } else {
        phi_399_ = _e52.w;
    }
    let _e404 = phi_399_;
    let _e405 = _e80.xyz;
    let _e406 = bitcast<vec3<u32>>(_e405);
    let _e407 = (_e406 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e413 = _e100.xyz;
    let _e414 = bitcast<vec3<u32>>(_e413);
    let _e415 = (_e414 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e421 = _e120.xyz;
    let _e422 = bitcast<vec3<u32>>(_e421);
    let _e423 = (_e422 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e430 = max(max(max(_e407.x, _e407.y), _e407.z), max(max(max(_e415.x, _e415.y), _e415.z), max(max(_e423.x, _e423.y), _e423.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_432_ = true;
            if (_e430 != 0u) {
                phi_432_ = (_e430 >= 2139095040u);
            }
            let _e435 = phi_432_;
            phi_441_ = true;
            if !(_e435) {
                phi_440_ = false;
                if (_e430 >= 841731191u) {
                    phi_440_ = (_e430 <= 1287568416u);
                }
                let _e440 = phi_440_;
                phi_441_ = _e440;
            }
            let _e442 = phi_441_;
            if _e442 {
                phi_448_ = 0i;
                break;
            }
            phi_448_ = clamp((127i - bitcast<i32>((_e430 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e449 = phi_448_;
    phi_520_ = _e80;
    phi_521_ = _e100;
    phi_522_ = _e120;
    if (_e449 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e456 = bitcast<f32>((bitcast<u32>((_e449 + 127i)) << bitcast<u32>(23u)));
                let _e457 = (_e405 * _e456);
                let _e458 = (_e449 <= 22i);
                local_4 = _e456;
                local_5 = _e458;
                local_6 = _e456;
                local_7 = _e458;
                if _e458 {
                    phi_476_ = _e457;
                    break;
                }
                phi_476_ = select(_e457, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e406 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e449 - 22i)) << bitcast<u32>(23u))))) | (_e406 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e406 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e475 = phi_476_;
        switch bitcast<i32>(0u) {
            default: {
                let _e483 = local_4;
                let _e484 = (_e413 * _e483);
                let _e486 = local_5;
                if _e486 {
                    phi_497_ = _e484;
                    break;
                }
                phi_497_ = select(_e484, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e414 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e449 - 22i)) << bitcast<u32>(23u))))) | (_e414 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e414 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e503 = phi_497_;
        switch bitcast<i32>(0u) {
            default: {
                let _e511 = local_6;
                let _e512 = (_e421 * _e511);
                let _e514 = local_7;
                if _e514 {
                    phi_518_ = _e512;
                    break;
                }
                phi_518_ = select(_e512, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e422 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e449 - 22i)) << bitcast<u32>(23u))))) | (_e422 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e422 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e531 = phi_518_;
        phi_520_ = vec4<f32>(_e475.x, _e475.y, _e475.z, _e80.w);
        phi_521_ = vec4<f32>(_e503.x, _e503.y, _e503.z, _e100.w);
        phi_522_ = vec4<f32>(_e531.x, _e531.y, _e531.z, _e120.w);
    }
    let _e538 = phi_520_;
    let _e540 = phi_521_;
    let _e542 = phi_522_;
    let _e562 = (((vec3<f32>(_e538.x, _e540.x, _e542.x) * _e52.x) + (vec3<f32>(_e538.y, _e540.y, _e542.y) * _e52.y)) + (vec3<f32>(_e538.z, _e540.z, _e542.z) * _e52.z));
    out_u002e_var_u002e_TEXCOORD0_ = _e222;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e371.x, _e373.x, _e375.x) * _e51.x) + (vec3<f32>(_e371.y, _e373.y, _e375.y) * _e51.y)) + (vec3<f32>(_e371.z, _e373.z, _e375.z) * _e51.z));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e562.x, _e562.y, _e562.z, _e404);
    out_u002e_var_u002e_TEXCOORD3_ = _e195;
    out_u002e_var_u002e_TEXCOORD4_ = (_e398 | (u32(_e160.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = vec2<f32>(0f, 0f);
    out_u002e_var_u002e_TEXCOORD6_ = 0u;
    global_1 = ((((_e224[0] * _e222.x) + (_e224[1] * _e222.y)) + (_e224[2] * _e222.z)) + _e224[3]);
    return;
}

@vertex
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec3<f32>, @location(1) in_u002e_var_u002e_TEXCOORD1_: vec3<f32>, @location(2) in_u002e_var_u002e_TEXCOORD2_: vec4<f32>, @location(3) in_u002e_var_u002e_TEXCOORD3_: vec2<f32>, @builtin(instance_index) param: u32) -> VertexOutput {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    in_u002e_var_u002e_TEXCOORD1_1 = in_u002e_var_u002e_TEXCOORD1_;
    in_u002e_var_u002e_TEXCOORD2_1 = in_u002e_var_u002e_TEXCOORD2_;
    in_u002e_var_u002e_TEXCOORD3_1 = in_u002e_var_u002e_TEXCOORD3_;
    global = param;
    main_1();
    let _e19 = global_1.y;
    global_1.y = -(_e19);
    let _e21 = out_u002e_var_u002e_TEXCOORD0_;
    let _e22 = out_u002e_var_u002e_TEXCOORD1_;
    let _e23 = out_u002e_var_u002e_TEXCOORD2_;
    let _e24 = out_u002e_var_u002e_TEXCOORD3_;
    let _e25 = out_u002e_var_u002e_TEXCOORD4_;
    let _e26 = out_u002e_var_u002e_TEXCOORD5_;
    let _e27 = out_u002e_var_u002e_TEXCOORD6_;
    let _e28 = global_1;
    return VertexOutput(_e21, _e22, _e23, _e24, _e25, _e26, _e27, _e28);
}
