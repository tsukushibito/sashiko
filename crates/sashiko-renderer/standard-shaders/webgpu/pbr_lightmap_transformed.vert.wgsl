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
    var phi_223_: vec2<f32>;
    var phi_224_: vec3<f32>;
    var phi_285_: bool;
    var phi_293_: bool;
    var phi_294_: bool;
    var phi_301_: i32;
    var phi_329_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_350_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_371_: vec3<f32>;
    var phi_373_: vec4<f32>;
    var phi_374_: vec4<f32>;
    var phi_375_: vec4<f32>;
    var phi_401_: f32;
    var phi_434_: bool;
    var phi_442_: bool;
    var phi_443_: bool;
    var phi_450_: i32;
    var phi_478_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_499_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_520_: vec3<f32>;
    var phi_522_: vec4<f32>;
    var phi_523_: vec4<f32>;
    var phi_524_: vec4<f32>;

    let _e51 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e52 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e53 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e54 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e55 = in_u002e_var_u002e_TEXCOORD4_1;
    let _e56 = global;
    let _e58 = parameters.first_transform;
    let _e59 = min(_e58, 1023u);
    let _e63 = ((_e59 + min(_e56, (1023u - _e59))) * 96u);
    let _e65 = (_e63 >> bitcast<u32>(2u));
    let _e68 = transform_table.member[_e65];
    let _e72 = transform_table.member[(_e65 + 1u)];
    let _e76 = transform_table.member[(_e65 + 2u)];
    let _e80 = transform_table.member[(_e65 + 3u)];
    let _e82 = bitcast<vec4<f32>>(vec4<u32>(_e68, _e72, _e76, _e80));
    let _e85 = ((_e63 + 16u) >> bitcast<u32>(2u));
    let _e88 = transform_table.member[_e85];
    let _e92 = transform_table.member[(_e85 + 1u)];
    let _e96 = transform_table.member[(_e85 + 2u)];
    let _e100 = transform_table.member[(_e85 + 3u)];
    let _e102 = bitcast<vec4<f32>>(vec4<u32>(_e88, _e92, _e96, _e100));
    let _e105 = ((_e63 + 32u) >> bitcast<u32>(2u));
    let _e108 = transform_table.member[_e105];
    let _e112 = transform_table.member[(_e105 + 1u)];
    let _e116 = transform_table.member[(_e105 + 2u)];
    let _e120 = transform_table.member[(_e105 + 3u)];
    let _e122 = bitcast<vec4<f32>>(vec4<u32>(_e108, _e112, _e116, _e120));
    let _e125 = ((_e63 + 48u) >> bitcast<u32>(2u));
    let _e128 = transform_table.member[_e125];
    let _e132 = transform_table.member[(_e125 + 1u)];
    let _e136 = transform_table.member[(_e125 + 2u)];
    let _e140 = transform_table.member[(_e125 + 3u)];
    let _e142 = bitcast<vec4<f32>>(vec4<u32>(_e128, _e132, _e136, _e140));
    let _e145 = ((_e63 + 64u) >> bitcast<u32>(2u));
    let _e148 = transform_table.member[_e145];
    let _e152 = transform_table.member[(_e145 + 1u)];
    let _e156 = transform_table.member[(_e145 + 2u)];
    let _e160 = transform_table.member[(_e145 + 3u)];
    let _e162 = bitcast<vec4<f32>>(vec4<u32>(_e148, _e152, _e156, _e160));
    let _e165 = ((_e63 + 80u) >> bitcast<u32>(2u));
    let _e168 = transform_table.member[_e165];
    let _e172 = transform_table.member[(_e165 + 1u)];
    let _e176 = transform_table.member[(_e165 + 2u)];
    let _e180 = transform_table.member[(_e165 + 3u)];
    let _e182 = bitcast<vec4<f32>>(vec4<u32>(_e168, _e172, _e176, _e180));
    phi_223_ = _e54;
    phi_224_ = _e51;
    if (_e182.w >= 1f) {
        let _e192 = vec3<f32>(_e51.x, mix(_e51.y, _e54.x, (_e182.w - 1f)), _e51.z);
        phi_223_ = (_e192.xz * _e54.y);
        phi_224_ = _e192;
    }
    let _e197 = phi_223_;
    let _e199 = phi_224_;
    let _e224 = ((((vec3<f32>(_e82.x, _e102.x, _e122.x) * _e199.x) + (vec3<f32>(_e82.y, _e102.y, _e122.y) * _e199.y)) + (vec3<f32>(_e82.z, _e102.z, _e122.z) * _e199.z)) + vec3<f32>(_e82.w, _e102.w, _e122.w));
    let _e226 = camera.view_projection;
    let _e240 = _e142.xyz;
    let _e241 = bitcast<vec3<u32>>(_e240);
    let _e242 = (_e241 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e248 = _e162.xyz;
    let _e249 = bitcast<vec3<u32>>(_e248);
    let _e250 = (_e249 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e256 = _e182.xyz;
    let _e257 = bitcast<vec3<u32>>(_e256);
    let _e258 = (_e257 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e265 = max(max(max(_e242.x, _e242.y), _e242.z), max(max(max(_e250.x, _e250.y), _e250.z), max(max(_e258.x, _e258.y), _e258.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_285_ = true;
            if (_e265 != 0u) {
                phi_285_ = (_e265 >= 2139095040u);
            }
            let _e270 = phi_285_;
            phi_294_ = true;
            if !(_e270) {
                phi_293_ = false;
                if (_e265 >= 841731191u) {
                    phi_293_ = (_e265 <= 1287568416u);
                }
                let _e275 = phi_293_;
                phi_294_ = _e275;
            }
            let _e277 = phi_294_;
            if _e277 {
                phi_301_ = 0i;
                break;
            }
            phi_301_ = clamp((127i - bitcast<i32>((_e265 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e284 = phi_301_;
    phi_373_ = _e142;
    phi_374_ = _e162;
    phi_375_ = _e182;
    if (_e284 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e291 = bitcast<f32>((bitcast<u32>((_e284 + 127i)) << bitcast<u32>(23u)));
                let _e292 = (_e240 * _e291);
                let _e293 = (_e284 <= 22i);
                local = _e291;
                local_1 = _e293;
                local_2 = _e291;
                local_3 = _e293;
                if _e293 {
                    phi_329_ = _e292;
                    break;
                }
                phi_329_ = select(_e292, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e241 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e284 - 22i)) << bitcast<u32>(23u))))) | (_e241 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e241 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e310 = phi_329_;
        switch bitcast<i32>(0u) {
            default: {
                let _e318 = local;
                let _e319 = (_e248 * _e318);
                let _e321 = local_1;
                if _e321 {
                    phi_350_ = _e319;
                    break;
                }
                phi_350_ = select(_e319, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e249 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e284 - 22i)) << bitcast<u32>(23u))))) | (_e249 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e249 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e338 = phi_350_;
        switch bitcast<i32>(0u) {
            default: {
                let _e346 = local_2;
                let _e347 = (_e256 * _e346);
                let _e349 = local_3;
                if _e349 {
                    phi_371_ = _e347;
                    break;
                }
                phi_371_ = select(_e347, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e257 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e284 - 22i)) << bitcast<u32>(23u))))) | (_e257 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e257 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e366 = phi_371_;
        phi_373_ = vec4<f32>(_e310.x, _e310.y, _e310.z, _e142.w);
        phi_374_ = vec4<f32>(_e338.x, _e338.y, _e338.z, _e162.w);
        phi_375_ = vec4<f32>(_e366.x, _e366.y, _e366.z, _e182.w);
    }
    let _e373 = phi_373_;
    let _e375 = phi_374_;
    let _e377 = phi_375_;
    let _e400 = select(0u, 1u, (_e142.w < 0f));
    if (_e400 != 0u) {
        phi_401_ = -(_e53.w);
    } else {
        phi_401_ = _e53.w;
    }
    let _e406 = phi_401_;
    let _e407 = _e82.xyz;
    let _e408 = bitcast<vec3<u32>>(_e407);
    let _e409 = (_e408 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e415 = _e102.xyz;
    let _e416 = bitcast<vec3<u32>>(_e415);
    let _e417 = (_e416 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e423 = _e122.xyz;
    let _e424 = bitcast<vec3<u32>>(_e423);
    let _e425 = (_e424 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e432 = max(max(max(_e409.x, _e409.y), _e409.z), max(max(max(_e417.x, _e417.y), _e417.z), max(max(_e425.x, _e425.y), _e425.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_434_ = true;
            if (_e432 != 0u) {
                phi_434_ = (_e432 >= 2139095040u);
            }
            let _e437 = phi_434_;
            phi_443_ = true;
            if !(_e437) {
                phi_442_ = false;
                if (_e432 >= 841731191u) {
                    phi_442_ = (_e432 <= 1287568416u);
                }
                let _e442 = phi_442_;
                phi_443_ = _e442;
            }
            let _e444 = phi_443_;
            if _e444 {
                phi_450_ = 0i;
                break;
            }
            phi_450_ = clamp((127i - bitcast<i32>((_e432 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e451 = phi_450_;
    phi_522_ = _e82;
    phi_523_ = _e102;
    phi_524_ = _e122;
    if (_e451 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e458 = bitcast<f32>((bitcast<u32>((_e451 + 127i)) << bitcast<u32>(23u)));
                let _e459 = (_e407 * _e458);
                let _e460 = (_e451 <= 22i);
                local_4 = _e458;
                local_5 = _e460;
                local_6 = _e458;
                local_7 = _e460;
                if _e460 {
                    phi_478_ = _e459;
                    break;
                }
                phi_478_ = select(_e459, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e408 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e451 - 22i)) << bitcast<u32>(23u))))) | (_e408 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e408 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e477 = phi_478_;
        switch bitcast<i32>(0u) {
            default: {
                let _e485 = local_4;
                let _e486 = (_e415 * _e485);
                let _e488 = local_5;
                if _e488 {
                    phi_499_ = _e486;
                    break;
                }
                phi_499_ = select(_e486, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e416 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e451 - 22i)) << bitcast<u32>(23u))))) | (_e416 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e416 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e505 = phi_499_;
        switch bitcast<i32>(0u) {
            default: {
                let _e513 = local_6;
                let _e514 = (_e423 * _e513);
                let _e516 = local_7;
                if _e516 {
                    phi_520_ = _e514;
                    break;
                }
                phi_520_ = select(_e514, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e424 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e451 - 22i)) << bitcast<u32>(23u))))) | (_e424 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e424 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e533 = phi_520_;
        phi_522_ = vec4<f32>(_e477.x, _e477.y, _e477.z, _e82.w);
        phi_523_ = vec4<f32>(_e505.x, _e505.y, _e505.z, _e102.w);
        phi_524_ = vec4<f32>(_e533.x, _e533.y, _e533.z, _e122.w);
    }
    let _e540 = phi_522_;
    let _e542 = phi_523_;
    let _e544 = phi_524_;
    let _e564 = (((vec3<f32>(_e540.x, _e542.x, _e544.x) * _e53.x) + (vec3<f32>(_e540.y, _e542.y, _e544.y) * _e53.y)) + (vec3<f32>(_e540.z, _e542.z, _e544.z) * _e53.z));
    let _e576 = parameters.slot;
    out_u002e_var_u002e_TEXCOORD0_ = _e224;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e373.x, _e375.x, _e377.x) * _e52.x) + (vec3<f32>(_e373.y, _e375.y, _e377.y) * _e52.y)) + (vec3<f32>(_e373.z, _e375.z, _e377.z) * _e52.z));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e564.x, _e564.y, _e564.z, _e406);
    out_u002e_var_u002e_TEXCOORD3_ = _e197;
    out_u002e_var_u002e_TEXCOORD4_ = (_e400 | (u32(_e162.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = _e55.xy;
    out_u002e_var_u002e_TEXCOORD6_ = (_e576 + u32(_e55.z));
    global_1 = ((((_e226[0] * _e224.x) + (_e226[1] * _e224.y)) + (_e226[2] * _e224.z)) + _e226[3]);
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
