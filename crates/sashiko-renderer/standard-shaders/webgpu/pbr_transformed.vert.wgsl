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
    var phi_248_: vec2<f32>;
    var phi_249_: vec2<f32>;
    var phi_250_: vec2<f32>;
    var phi_251_: vec3<f32>;
    var phi_312_: bool;
    var phi_320_: bool;
    var phi_321_: bool;
    var phi_328_: i32;
    var phi_356_: vec3<f32>;
    var local: f32;
    var local_1: bool;
    var phi_377_: vec3<f32>;
    var local_2: f32;
    var local_3: bool;
    var phi_398_: vec3<f32>;
    var phi_400_: vec4<f32>;
    var phi_401_: vec4<f32>;
    var phi_402_: vec4<f32>;
    var phi_428_: f32;
    var phi_461_: bool;
    var phi_469_: bool;
    var phi_470_: bool;
    var phi_477_: i32;
    var phi_505_: vec3<f32>;
    var local_4: f32;
    var local_5: bool;
    var phi_526_: vec3<f32>;
    var local_6: f32;
    var local_7: bool;
    var phi_547_: vec3<f32>;
    var phi_549_: vec4<f32>;
    var phi_550_: vec4<f32>;
    var phi_551_: vec4<f32>;

    let _e53 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e54 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e55 = in_u002e_var_u002e_TEXCOORD2_1;
    let _e56 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e57 = global;
    let _e59 = parameters.first_transform;
    let _e60 = min(_e59, 1023u);
    let _e64 = ((_e60 + min(_e57, (1023u - _e60))) * 96u);
    let _e66 = (_e64 >> bitcast<u32>(2u));
    let _e69 = transform_table.member[_e66];
    let _e73 = transform_table.member[(_e66 + 1u)];
    let _e77 = transform_table.member[(_e66 + 2u)];
    let _e81 = transform_table.member[(_e66 + 3u)];
    let _e83 = bitcast<vec4<f32>>(vec4<u32>(_e69, _e73, _e77, _e81));
    let _e86 = ((_e64 + 16u) >> bitcast<u32>(2u));
    let _e89 = transform_table.member[_e86];
    let _e93 = transform_table.member[(_e86 + 1u)];
    let _e97 = transform_table.member[(_e86 + 2u)];
    let _e101 = transform_table.member[(_e86 + 3u)];
    let _e103 = bitcast<vec4<f32>>(vec4<u32>(_e89, _e93, _e97, _e101));
    let _e106 = ((_e64 + 32u) >> bitcast<u32>(2u));
    let _e109 = transform_table.member[_e106];
    let _e113 = transform_table.member[(_e106 + 1u)];
    let _e117 = transform_table.member[(_e106 + 2u)];
    let _e121 = transform_table.member[(_e106 + 3u)];
    let _e123 = bitcast<vec4<f32>>(vec4<u32>(_e109, _e113, _e117, _e121));
    let _e126 = ((_e64 + 48u) >> bitcast<u32>(2u));
    let _e129 = transform_table.member[_e126];
    let _e133 = transform_table.member[(_e126 + 1u)];
    let _e137 = transform_table.member[(_e126 + 2u)];
    let _e141 = transform_table.member[(_e126 + 3u)];
    let _e143 = bitcast<vec4<f32>>(vec4<u32>(_e129, _e133, _e137, _e141));
    let _e146 = ((_e64 + 64u) >> bitcast<u32>(2u));
    let _e149 = transform_table.member[_e146];
    let _e153 = transform_table.member[(_e146 + 1u)];
    let _e157 = transform_table.member[(_e146 + 2u)];
    let _e161 = transform_table.member[(_e146 + 3u)];
    let _e163 = bitcast<vec4<f32>>(vec4<u32>(_e149, _e153, _e157, _e161));
    let _e166 = ((_e64 + 80u) >> bitcast<u32>(2u));
    let _e169 = transform_table.member[_e166];
    let _e173 = transform_table.member[(_e166 + 1u)];
    let _e177 = transform_table.member[(_e166 + 2u)];
    let _e181 = transform_table.member[(_e166 + 3u)];
    let _e183 = bitcast<vec4<f32>>(vec4<u32>(_e169, _e173, _e177, _e181));
    if (_e183.w >= 1f) {
        let _e193 = vec3<f32>(_e53.x, mix(_e53.y, _e56.x, (_e183.w - 1f)), _e53.z);
        phi_250_ = (_e193.xz * _e56.y);
        phi_251_ = _e193;
    } else {
        phi_249_ = _e56;
        if (_e183.w < 0f) {
            let _e200 = u32(min(-(_e183.w), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e200 == 0u) {
                        phi_248_ = _e56;
                        break;
                    }
                    phi_248_ = ((_e56 + vec2<f32>(f32((_e200 & 15u)), f32(((_e200 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e200 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e218 = phi_248_;
            phi_249_ = _e218;
        }
        let _e220 = phi_249_;
        phi_250_ = _e220;
        phi_251_ = _e53;
    }
    let _e222 = phi_250_;
    let _e224 = phi_251_;
    let _e249 = ((((vec3<f32>(_e83.x, _e103.x, _e123.x) * _e224.x) + (vec3<f32>(_e83.y, _e103.y, _e123.y) * _e224.y)) + (vec3<f32>(_e83.z, _e103.z, _e123.z) * _e224.z)) + vec3<f32>(_e83.w, _e103.w, _e123.w));
    let _e251 = camera.view_projection;
    let _e265 = _e143.xyz;
    let _e266 = bitcast<vec3<u32>>(_e265);
    let _e267 = (_e266 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e273 = _e163.xyz;
    let _e274 = bitcast<vec3<u32>>(_e273);
    let _e275 = (_e274 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e281 = _e183.xyz;
    let _e282 = bitcast<vec3<u32>>(_e281);
    let _e283 = (_e282 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e290 = max(max(max(_e267.x, _e267.y), _e267.z), max(max(max(_e275.x, _e275.y), _e275.z), max(max(_e283.x, _e283.y), _e283.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_312_ = true;
            if (_e290 != 0u) {
                phi_312_ = (_e290 >= 2139095040u);
            }
            let _e295 = phi_312_;
            phi_321_ = true;
            if !(_e295) {
                phi_320_ = false;
                if (_e290 >= 841731191u) {
                    phi_320_ = (_e290 <= 1287568416u);
                }
                let _e300 = phi_320_;
                phi_321_ = _e300;
            }
            let _e302 = phi_321_;
            if _e302 {
                phi_328_ = 0i;
                break;
            }
            phi_328_ = clamp((127i - bitcast<i32>((_e290 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e309 = phi_328_;
    phi_400_ = _e143;
    phi_401_ = _e163;
    phi_402_ = _e183;
    if (_e309 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e316 = bitcast<f32>((bitcast<u32>((_e309 + 127i)) << bitcast<u32>(23u)));
                let _e317 = (_e265 * _e316);
                let _e318 = (_e309 <= 22i);
                local = _e316;
                local_1 = _e318;
                local_2 = _e316;
                local_3 = _e318;
                if _e318 {
                    phi_356_ = _e317;
                    break;
                }
                phi_356_ = select(_e317, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e266 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e309 - 22i)) << bitcast<u32>(23u))))) | (_e266 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e266 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e335 = phi_356_;
        switch bitcast<i32>(0u) {
            default: {
                let _e343 = local;
                let _e344 = (_e273 * _e343);
                let _e346 = local_1;
                if _e346 {
                    phi_377_ = _e344;
                    break;
                }
                phi_377_ = select(_e344, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e274 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e309 - 22i)) << bitcast<u32>(23u))))) | (_e274 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e274 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e363 = phi_377_;
        switch bitcast<i32>(0u) {
            default: {
                let _e371 = local_2;
                let _e372 = (_e281 * _e371);
                let _e374 = local_3;
                if _e374 {
                    phi_398_ = _e372;
                    break;
                }
                phi_398_ = select(_e372, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e282 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e309 - 22i)) << bitcast<u32>(23u))))) | (_e282 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e282 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e391 = phi_398_;
        phi_400_ = vec4<f32>(_e335.x, _e335.y, _e335.z, _e143.w);
        phi_401_ = vec4<f32>(_e363.x, _e363.y, _e363.z, _e163.w);
        phi_402_ = vec4<f32>(_e391.x, _e391.y, _e391.z, _e183.w);
    }
    let _e398 = phi_400_;
    let _e400 = phi_401_;
    let _e402 = phi_402_;
    let _e425 = select(0u, 1u, (_e143.w < 0f));
    if (_e425 != 0u) {
        phi_428_ = -(_e55.w);
    } else {
        phi_428_ = _e55.w;
    }
    let _e431 = phi_428_;
    let _e432 = _e83.xyz;
    let _e433 = bitcast<vec3<u32>>(_e432);
    let _e434 = (_e433 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e440 = _e103.xyz;
    let _e441 = bitcast<vec3<u32>>(_e440);
    let _e442 = (_e441 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e448 = _e123.xyz;
    let _e449 = bitcast<vec3<u32>>(_e448);
    let _e450 = (_e449 & vec3<u32>(2147483647u, 2147483647u, 2147483647u));
    let _e457 = max(max(max(_e434.x, _e434.y), _e434.z), max(max(max(_e442.x, _e442.y), _e442.z), max(max(_e450.x, _e450.y), _e450.z)));
    switch bitcast<i32>(0u) {
        default: {
            phi_461_ = true;
            if (_e457 != 0u) {
                phi_461_ = (_e457 >= 2139095040u);
            }
            let _e462 = phi_461_;
            phi_470_ = true;
            if !(_e462) {
                phi_469_ = false;
                if (_e457 >= 841731191u) {
                    phi_469_ = (_e457 <= 1287568416u);
                }
                let _e467 = phi_469_;
                phi_470_ = _e467;
            }
            let _e469 = phi_470_;
            if _e469 {
                phi_477_ = 0i;
                break;
            }
            phi_477_ = clamp((127i - bitcast<i32>((_e457 >> bitcast<u32>(23u)))), -126i, 126i);
            break;
        }
    }
    let _e476 = phi_477_;
    phi_549_ = _e83;
    phi_550_ = _e103;
    phi_551_ = _e123;
    if (_e476 != 0i) {
        switch bitcast<i32>(0u) {
            default: {
                let _e483 = bitcast<f32>((bitcast<u32>((_e476 + 127i)) << bitcast<u32>(23u)));
                let _e484 = (_e432 * _e483);
                let _e485 = (_e476 <= 22i);
                local_4 = _e483;
                local_5 = _e485;
                local_6 = _e483;
                local_7 = _e485;
                if _e485 {
                    phi_505_ = _e484;
                    break;
                }
                phi_505_ = select(_e484, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e433 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e476 - 22i)) << bitcast<u32>(23u))))) | (_e433 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e433 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e502 = phi_505_;
        switch bitcast<i32>(0u) {
            default: {
                let _e510 = local_4;
                let _e511 = (_e440 * _e510);
                let _e513 = local_5;
                if _e513 {
                    phi_526_ = _e511;
                    break;
                }
                phi_526_ = select(_e511, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e441 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e476 - 22i)) << bitcast<u32>(23u))))) | (_e441 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e441 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e530 = phi_526_;
        switch bitcast<i32>(0u) {
            default: {
                let _e538 = local_6;
                let _e539 = (_e448 * _e538);
                let _e541 = local_7;
                if _e541 {
                    phi_547_ = _e539;
                    break;
                }
                phi_547_ = select(_e539, bitcast<vec3<f32>>((bitcast<vec3<u32>>((vec3<f32>((_e449 & vec3<u32>(8388607u, 8388607u, 8388607u))) * bitcast<f32>((bitcast<u32>((_e476 - 22i)) << bitcast<u32>(23u))))) | (_e449 & vec3<u32>(2147483648u, 2147483648u, 2147483648u)))), ((_e449 & vec3<u32>(2139095040u, 2139095040u, 2139095040u)) == vec3<u32>(0u, 0u, 0u)));
                break;
            }
        }
        let _e558 = phi_547_;
        phi_549_ = vec4<f32>(_e502.x, _e502.y, _e502.z, _e83.w);
        phi_550_ = vec4<f32>(_e530.x, _e530.y, _e530.z, _e103.w);
        phi_551_ = vec4<f32>(_e558.x, _e558.y, _e558.z, _e123.w);
    }
    let _e565 = phi_549_;
    let _e567 = phi_550_;
    let _e569 = phi_551_;
    let _e589 = (((vec3<f32>(_e565.x, _e567.x, _e569.x) * _e55.x) + (vec3<f32>(_e565.y, _e567.y, _e569.y) * _e55.y)) + (vec3<f32>(_e565.z, _e567.z, _e569.z) * _e55.z));
    out_u002e_var_u002e_TEXCOORD0_ = _e249;
    out_u002e_var_u002e_TEXCOORD1_ = (((vec3<f32>(_e398.x, _e400.x, _e402.x) * _e54.x) + (vec3<f32>(_e398.y, _e400.y, _e402.y) * _e54.y)) + (vec3<f32>(_e398.z, _e400.z, _e402.z) * _e54.z));
    out_u002e_var_u002e_TEXCOORD2_ = vec4<f32>(_e589.x, _e589.y, _e589.z, _e431);
    out_u002e_var_u002e_TEXCOORD3_ = _e222;
    out_u002e_var_u002e_TEXCOORD4_ = (_e425 | (u32(_e163.w) << bitcast<u32>(1u)));
    out_u002e_var_u002e_TEXCOORD5_ = vec2<f32>(0f, 0f);
    out_u002e_var_u002e_TEXCOORD6_ = 0u;
    global_1 = ((((_e251[0] * _e249.x) + (_e251[1] * _e249.y)) + (_e251[2] * _e249.z)) + _e251[3]);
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
