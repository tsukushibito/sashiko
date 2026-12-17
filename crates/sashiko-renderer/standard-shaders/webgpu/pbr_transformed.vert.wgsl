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
    var phi_251_: vec2<f32>;
    var phi_252_: vec2<f32>;
    var phi_253_: vec2<f32>;
    var phi_254_: vec3<f32>;
    var phi_315_: bool;
    var phi_323_: bool;
    var phi_324_: bool;
    var phi_331_: i32;
    var phi_359_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_380_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_401_: vec3<f32>;
    var phi_403_: vec4<f32>;
    var phi_404_: vec4<f32>;
    var phi_405_: vec4<f32>;
    var phi_436_: f32;
    var phi_469_: bool;
    var phi_477_: bool;
    var phi_478_: bool;
    var phi_485_: i32;
    var phi_513_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_534_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_555_: vec3<f32>;
    var phi_557_: vec4<f32>;
    var phi_558_: vec4<f32>;
    var phi_559_: vec4<f32>;

    let _e56 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e57 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e58 = in_u002e_var_u002e_TEXCOORD3_1;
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
        let _e195 = vec3<f32>(_e56.x, mix(_e56.y, _e58.x, (_e185.w - 1f)), _e56.z);
        phi_253_ = (_e195.xz * _e58.y);
        phi_254_ = _e195;
    } else {
        phi_252_ = _e58;
        if (_e185.w < 0f) {
            let _e202 = u32(min(-(_e185.w), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e202 == 0u) {
                        phi_251_ = _e58;
                        break;
                    }
                    phi_251_ = ((_e58 + vec2<f32>(f32((_e202 & 15u)), f32(((_e202 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e202 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e220 = phi_251_;
            phi_252_ = _e220;
        }
        let _e222 = phi_252_;
        phi_253_ = _e222;
        phi_254_ = _e56;
    }
    let _e224 = phi_253_;
    let _e226 = phi_254_;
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
            phi_315_ = true;
            if (_e292 != 0u) {
                phi_315_ = (_e292 >= 2139095040u);
            }
            let _e297 = phi_315_;
            phi_324_ = true;
            if !(_e297) {
                phi_323_ = false;
                if (_e292 >= 841731191u) {
                    phi_323_ = (_e292 <= 1287568416u);
                }
                let _e302 = phi_323_;
                phi_324_ = _e302;
            }
            let _e304 = phi_324_;
            if _e304 {
                phi_331_ = 0i;
                break;
            }
            phi_331_ = clamp((127i - bitcast<i32>((_e292 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e311 = phi_331_;
    phi_403_ = _e145;
    phi_404_ = _e165;
    phi_405_ = _e185;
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
                    phi_359_ = _e319;
                    break;
                }
                phi_359_ = select(_e319, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e268 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e268 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e268 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e337 = phi_359_;
        switch bitcast<i32>(0u) {
            default: {
                let _e345 = local;
                let _e346 = (_e275 * _e345);
                let _e348 = local_1;
                if _e348 {
                    phi_380_ = _e346;
                    break;
                }
                phi_380_ = select(_e346, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e276 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e276 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e276 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e365 = phi_380_;
        switch bitcast<i32>(0u) {
            default: {
                let _e373 = local_2;
                let _e374 = (_e283 * _e373);
                let _e376 = local_3;
                if _e376 {
                    phi_401_ = _e374;
                    break;
                }
                phi_401_ = select(_e374, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e284 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e311 - 22i)) << bitcast<u32>(23u))))) | (_e284 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e284 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e393 = phi_401_;
        phi_403_ = vec4<f32>(_e337.x, _e337.y, _e337.z, _e145.w);
        phi_404_ = vec4<f32>(_e365.x, _e365.y, _e365.z, _e165.w);
        phi_405_ = vec4<f32>(_e393.x, _e393.y, _e393.z, _e185.w);
    }
    let _e400 = phi_403_;
    let _e402 = phi_404_;
    let _e404 = phi_405_;
    let _e410 = in_u002e_var_u002e_TEXCOORD1_1[0i];
    let _e417 = in_u002e_var_u002e_TEXCOORD1_1[1i];
    let _e424 = in_u002e_var_u002e_TEXCOORD1_1[2i];
    let _e430 = select(0u, 1u, (_e145.w < 0f));
    if (_e430 != 0u) {
        let _e433 = in_u002e_var_u002e_TEXCOORD2_1[3i];
        phi_436_ = -(_e433);
    } else {
        let _e436 = in_u002e_var_u002e_TEXCOORD2_1[3i];
        phi_436_ = _e436;
    }
    let _e438 = phi_436_;
    let _e439 = _e85.xyz;
    let _e440 = bitcast<vec3<u32>>(_e439);
    let _e441 = (_e440 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e447 = _e105.xyz;
    let _e448 = bitcast<vec3<u32>>(_e447);
    let _e449 = (_e448 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e455 = _e125.xyz;
    let _e456 = bitcast<vec3<u32>>(_e455);
    let _e457 = (_e456 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e464 = max(max(max(_e441.x, _e441.y), _e441.z), max(max(max(_e449.x, _e449.y), _e449.z), max(max(_e457.x, _e457.y), _e457.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_469_ = true;
            if (_e464 != 0u) {
                phi_469_ = (_e464 >= 2139095040u);
            }
            let _e469 = phi_469_;
            phi_478_ = true;
            if !(_e469) {
                phi_477_ = false;
                if (_e464 >= 841731191u) {
                    phi_477_ = (_e464 <= 1287568416u);
                }
                let _e474 = phi_477_;
                phi_478_ = _e474;
            }
            let _e476 = phi_478_;
            if _e476 {
                phi_485_ = 0i;
                break;
            }
            phi_485_ = clamp((127i - bitcast<i32>((_e464 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e483 = phi_485_;
    phi_557_ = _e85;
    phi_558_ = _e105;
    phi_559_ = _e125;
    if (_e483 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e490 = bitcast<f32>((bitcast<u32>((_e483 + 127i)) << bitcast<u32>(23u)));
                let _e491 = (_e439 * _e490);
                let _e492 = (_e483 <= 22i);
                local_4 = _e490;
                local_5 = _e492;
                local_6 = _e490;
                local_7 = _e492;
                if _e492 {
                    phi_513_ = _e491;
                    break;
                }
                phi_513_ = select(_e491, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e440 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e483 - 22i)) << bitcast<u32>(23u))))) | (_e440 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e440 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e509 = phi_513_;
        switch bitcast<i32>(0u) {
            default: {
                let _e517 = local_4;
                let _e518 = (_e447 * _e517);
                let _e520 = local_5;
                if _e520 {
                    phi_534_ = _e518;
                    break;
                }
                phi_534_ = select(_e518, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e448 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e483 - 22i)) << bitcast<u32>(23u))))) | (_e448 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e448 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e537 = phi_534_;
        switch bitcast<i32>(0u) {
            default: {
                let _e545 = local_6;
                let _e546 = (_e455 * _e545);
                let _e548 = local_7;
                if _e548 {
                    phi_555_ = _e546;
                    break;
                }
                phi_555_ = select(_e546, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e456 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e483 - 22i)) << bitcast<u32>(23u))))) | (_e456 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e456 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e565 = phi_555_;
        phi_557_ = vec4<f32>(_e509.x, _e509.y, _e509.z, _e85.w);
        phi_558_ = vec4<f32>(_e537.x, _e537.y, _e537.z, _e105.w);
        phi_559_ = vec4<f32>(_e565.x, _e565.y, _e565.z, _e125.w);
    }
    let _e572 = phi_557_;
    let _e574 = phi_558_;
    let _e576 = phi_559_;
    let _e596 = (((vec3<f32>(_e572.x, _e574.x, _e576.x) * _e57.x) + (vec3<f32>(_e572.y, _e574.y, _e576.y) * _e57.y)) + (vec3<f32>(_e572.z, _e574.z, _e576.z) * _e57.z));
    out_u002e_var_u002e_TEXCOORD0_ = _e251;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e400.x, _e402.x, _e404.x) * _e410) + (vec3<f32>(_e400.y, _e402.y, _e404.y) * _e417)) + (vec3<f32>(_e400.z, _e402.z, _e404.z) * _e424));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e596.x, _e596.y, _e596.z, _e438);
    out_u002e_var_u002e_TEXCOORD3_ = _e224;
    out_u002e_var_u002e_TEXCOORD4_ = (_e430 | (u32(_e165.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = vec2<f32>(0f, 0f);
    out_u002e_var_u002e_TEXCOORD6_ = 0u;
    global_1 = ((((_e253[0] * _e251.x) + (_e253[1] * _e251.y)) + (_e253[2] * _e251.z)) + _e253[3]);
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
