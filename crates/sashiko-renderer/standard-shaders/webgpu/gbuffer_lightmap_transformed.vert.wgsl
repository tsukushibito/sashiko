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
    var phi_250_: vec2<f32>;
    var phi_251_: vec2<f32>;
    var phi_252_: vec2<f32>;
    var phi_253_: vec3<f32>;
    var phi_314_: bool;
    var phi_322_: bool;
    var phi_323_: bool;
    var phi_330_: i32;
    var phi_358_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_379_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_400_: vec3<f32>;
    var phi_402_: vec4<f32>;
    var phi_403_: vec4<f32>;
    var phi_404_: vec4<f32>;
    var phi_430_: f32;
    var phi_463_: bool;
    var phi_471_: bool;
    var phi_472_: bool;
    var phi_479_: i32;
    var phi_507_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_528_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_549_: vec3<f32>;
    var phi_551_: vec4<f32>;
    var phi_552_: vec4<f32>;
    var phi_553_: vec4<f32>;

    let _e54 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e55 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e56 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e57 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e58 = in_u002e_var_u002e_TEXCOORD4_1;
    let _e59 = global;
    let _e61 = parameters.first_transform;
    let _e62 = min(_e61, 1023u);
    let _e66 = ((_e62 + min(_e59, (1023u - _e62))) * 96u);
    let _e68 = (_e66 >> bitcast<u32>(2u));
    let _e71 = transform_table.member[_e68];
    let _e75 = transform_table.member[(_e68 + 1u)];
    let _e79 = transform_table.member[(_e68 + 2u)];
    let _e83 = transform_table.member[(_e68 + 3u)];
    let _e85 = bitcast<vec4<f32>>(vec4<u32>(_e71, _e75, _e79, _e83));
    let _e88 = ((_e66 + 16u) >> bitcast<u32>(2u));
    let _e91 = transform_table.member[_e88];
    let _e95 = transform_table.member[(_e88 + 1u)];
    let _e99 = transform_table.member[(_e88 + 2u)];
    let _e103 = transform_table.member[(_e88 + 3u)];
    let _e105 = bitcast<vec4<f32>>(vec4<u32>(_e91, _e95, _e99, _e103));
    let _e108 = ((_e66 + 32u) >> bitcast<u32>(2u));
    let _e111 = transform_table.member[_e108];
    let _e115 = transform_table.member[(_e108 + 1u)];
    let _e119 = transform_table.member[(_e108 + 2u)];
    let _e123 = transform_table.member[(_e108 + 3u)];
    let _e125 = bitcast<vec4<f32>>(vec4<u32>(_e111, _e115, _e119, _e123));
    let _e128 = ((_e66 + 48u) >> bitcast<u32>(2u));
    let _e131 = transform_table.member[_e128];
    let _e135 = transform_table.member[(_e128 + 1u)];
    let _e139 = transform_table.member[(_e128 + 2u)];
    let _e143 = transform_table.member[(_e128 + 3u)];
    let _e145 = bitcast<vec4<f32>>(vec4<u32>(_e131, _e135, _e139, _e143));
    let _e148 = ((_e66 + 64u) >> bitcast<u32>(2u));
    let _e151 = transform_table.member[_e148];
    let _e155 = transform_table.member[(_e148 + 1u)];
    let _e159 = transform_table.member[(_e148 + 2u)];
    let _e163 = transform_table.member[(_e148 + 3u)];
    let _e165 = bitcast<vec4<f32>>(vec4<u32>(_e151, _e155, _e159, _e163));
    let _e168 = ((_e66 + 80u) >> bitcast<u32>(2u));
    let _e171 = transform_table.member[_e168];
    let _e175 = transform_table.member[(_e168 + 1u)];
    let _e179 = transform_table.member[(_e168 + 2u)];
    let _e183 = transform_table.member[(_e168 + 3u)];
    let _e185 = bitcast<vec4<f32>>(vec4<u32>(_e171, _e175, _e179, _e183));
    if (_e185.w >= 1f) {
        let _e195 = vec3<f32>(_e54.x, mix(_e54.y, _e57.x, (_e185.w - 1f)), _e54.z);
        phi_252_ = (_e195.xz * _e57.y);
        phi_253_ = _e195;
    } else {
        phi_251_ = _e57;
        if (_e185.w < 0f) {
            let _e202 = u32(min(-(_e185.w), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e202 == 0u) {
                        phi_250_ = _e57;
                        break;
                    }
                    phi_250_ = ((_e57 + vec2<f32>(f32((_e202 & 15u)), f32(((_e202 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e202 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e220 = phi_250_;
            phi_251_ = _e220;
        }
        let _e222 = phi_251_;
        phi_252_ = _e222;
        phi_253_ = _e54;
    }
    let _e224 = phi_252_;
    let _e226 = phi_253_;
    let _e251 = ((((vec3<f32>(_e85.x, _e105.x, _e125.x) * _e226.x) + (vec3<f32>(_e85.y, _e105.y, _e125.y) * _e226.y)) + (vec3<f32>(_e85.z, _e105.z, _e125.z) * _e226.z)) + vec3<f32>(_e85.w, _e105.w, _e125.w));
    let _e253 = camera.view_projection;
    let _e267 = _e145.xyz;
    let _e268 = bitcast<vec3<u32>>(_e267);
    let _e269 = (_e268 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e275 = _e165.xyz;
    let _e276 = bitcast<vec3<u32>>(_e275);
    let _e277 = (_e276 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e283 = _e185.xyz;
    let _e284 = bitcast<vec3<u32>>(_e283);
    let _e285 = (_e284 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e292 = max(max(max(_e269.x, _e269.y), _e269.z), max(max(max(_e277.x, _e277.y), _e277.z), max(max(_e285.x, _e285.y), _e285.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_314_ = true;
            if (_e292 != 0u) {
                phi_314_ = (_e292 >= 2139095040u);
            }
            let _e297 = phi_314_;
            phi_323_ = true;
            if !(_e297) {
                phi_322_ = false;
                if (_e292 >= 841731191u) {
                    phi_322_ = (_e292 <= 1287568416u);
                }
                let _e302 = phi_322_;
                phi_323_ = _e302;
            }
            let _e304 = phi_323_;
            if _e304 {
                phi_330_ = 0i;
                break;
            }
            phi_330_ = clamp((127i - bitcast<i32>((_e292 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e311 = phi_330_;
    phi_402_ = _e145;
    phi_403_ = _e165;
    phi_404_ = _e185;
    if (_e311 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e318 = bitcast<f32>((bitcast<u32>((_e311 + 127i)) << bitcast<u32>(23u)));
                let _e319 = (_e267 * _e318);
                let _e320 = (_e311 <= 22i);
                local = _e318;
                local_1 = _e320;
                local_2 = _e318;
                local_3 = _e320;
                if _e320 {
                    phi_358_ = _e319;
                    break;
                }
                phi_358_ = select(_e319, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e268 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e268 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e268 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e337 = phi_358_;
        switch bitcast<i32>(0u) {
            default: {
                let _e345 = local;
                let _e346 = (_e275 * _e345);
                let _e348 = local_1;
                if _e348 {
                    phi_379_ = _e346;
                    break;
                }
                phi_379_ = select(_e346, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e276 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e276 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e276 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e365 = phi_379_;
        switch bitcast<i32>(0u) {
            default: {
                let _e373 = local_2;
                let _e374 = (_e283 * _e373);
                let _e376 = local_3;
                if _e376 {
                    phi_400_ = _e374;
                    break;
                }
                phi_400_ = select(_e374, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e284 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e284 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e284 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e393 = phi_400_;
        phi_402_ = vec4<f32>(_e337.x, _e337.y, _e337.z, _e145.w);
        phi_403_ = vec4<f32>(_e365.x, _e365.y, _e365.z, _e165.w);
        phi_404_ = vec4<f32>(_e393.x, _e393.y, _e393.z, _e185.w);
    }
    let _e400 = phi_402_;
    let _e402 = phi_403_;
    let _e404 = phi_404_;
    let _e427 = select(0u, 1u, (_e145.w < 0f));
    if (_e427 != 0u) {
        phi_430_ = -(_e56.w);
    } else {
        phi_430_ = _e56.w;
    }
    let _e433 = phi_430_;
    let _e434 = _e85.xyz;
    let _e435 = bitcast<vec3<u32>>(_e434);
    let _e436 = (_e435 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e442 = _e105.xyz;
    let _e443 = bitcast<vec3<u32>>(_e442);
    let _e444 = (_e443 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e450 = _e125.xyz;
    let _e451 = bitcast<vec3<u32>>(_e450);
    let _e452 = (_e451 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e459 = max(max(max(_e436.x, _e436.y), _e436.z), max(max(max(_e444.x, _e444.y), _e444.z), max(max(_e452.x, _e452.y), _e452.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_463_ = true;
            if (_e459 != 0u) {
                phi_463_ = (_e459 >= 2139095040u);
            }
            let _e464 = phi_463_;
            phi_472_ = true;
            if !(_e464) {
                phi_471_ = false;
                if (_e459 >= 841731191u) {
                    phi_471_ = (_e459 <= 1287568416u);
                }
                let _e469 = phi_471_;
                phi_472_ = _e469;
            }
            let _e471 = phi_472_;
            if _e471 {
                phi_479_ = 0i;
                break;
            }
            phi_479_ = clamp((127i - bitcast<i32>((_e459 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e478 = phi_479_;
    phi_551_ = _e85;
    phi_552_ = _e105;
    phi_553_ = _e125;
    if (_e478 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e485 = bitcast<f32>((bitcast<u32>((_e478 + 127i)) << bitcast<u32>(23u)));
                let _e486 = (_e434 * _e485);
                let _e487 = (_e478 <= 22i);
                local_4 = _e485;
                local_5 = _e487;
                local_6 = _e485;
                local_7 = _e487;
                if _e487 {
                    phi_507_ = _e486;
                    break;
                }
                phi_507_ = select(_e486, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e435 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e478 - 22i)) << bitcast<u32>(23u))))) | (_e435 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e435 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e504 = phi_507_;
        switch bitcast<i32>(0u) {
            default: {
                let _e512 = local_4;
                let _e513 = (_e442 * _e512);
                let _e515 = local_5;
                if _e515 {
                    phi_528_ = _e513;
                    break;
                }
                phi_528_ = select(_e513, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e443 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e478 - 22i)) << bitcast<u32>(23u))))) | (_e443 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e443 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e532 = phi_528_;
        switch bitcast<i32>(0u) {
            default: {
                let _e540 = local_6;
                let _e541 = (_e450 * _e540);
                let _e543 = local_7;
                if _e543 {
                    phi_549_ = _e541;
                    break;
                }
                phi_549_ = select(_e541, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e451 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e478 - 22i)) << bitcast<u32>(23u))))) | (_e451 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e451 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e560 = phi_549_;
        phi_551_ = vec4<f32>(_e504.x, _e504.y, _e504.z, _e85.w);
        phi_552_ = vec4<f32>(_e532.x, _e532.y, _e532.z, _e105.w);
        phi_553_ = vec4<f32>(_e560.x, _e560.y, _e560.z, _e125.w);
    }
    let _e567 = phi_551_;
    let _e569 = phi_552_;
    let _e571 = phi_553_;
    let _e591 = (((vec3<f32>(_e567.x, _e569.x, _e571.x) * _e56.x) + (vec3<f32>(_e567.y, _e569.y, _e571.y) * _e56.y)) + (vec3<f32>(_e567.z, _e569.z, _e571.z) * _e56.z));
    let _e603 = parameters.slot;
    out_u002e_var_u002e_TEXCOORD0_ = _e251;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e400.x, _e402.x, _e404.x) * _e55.x) + (vec3<f32>(_e400.y, _e402.y, _e404.y) * _e55.y)) + (vec3<f32>(_e400.z, _e402.z, _e404.z) * _e55.z));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e591.x, _e591.y, _e591.z, _e433);
    out_u002e_var_u002e_TEXCOORD3_ = _e224;
    out_u002e_var_u002e_TEXCOORD4_ = (_e427 | (u32(_e165.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = _e58.xy;
    out_u002e_var_u002e_TEXCOORD6_ = (_e603 + u32(_e58.z));
    global_1 = ((((_e253[0] * _e251.x) + (_e253[1] * _e251.y)) + (_e253[2] * _e251.z)) + _e253[3]);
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
