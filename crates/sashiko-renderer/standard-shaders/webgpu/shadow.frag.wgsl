struct type_u002e_ConstantBuffer_u002e_MaterialData {
    base_factor: vec4<f32>,
    emissive_normal_scale: vec4<f32>,
    metallic_roughness_occlusion_cutoff: vec4<f32>,
    flags: vec4<u32>,
}

@group(0) @binding(1)
var<uniform> material: type_u002e_ConstantBuffer_u002e_MaterialData;
@group(1) @binding(0)
var base_image: texture_2d<f32>;
@group(1) @binding(4)
var material_sampler: sampler;
var<private> in_u002e_var_u002e_TEXCOORD0_1: vec2<f32>;
var<private> global: bool;

fn main_1() {
    var phi_101_: bool;
    var phi_102_: bool;
    var phi_141_: bool;
    var phi_161_: bool;
    var phi_170_: vec3<f32>;
    var phi_175_: bool;
    var phi_196_: u32;
    var local: bool;
    var phi_202_: bool;
    var local_1: bool;
    var phi_226_: bool;
    var phi_235_: vec3<f32>;
    var phi_240_: bool;
    var phi_261_: u32;
    var phi_286_: f32;
    var phi_298_: f32;
    var phi_308_: vec2<u32>;
    var phi_311_: u32;
    var phi_313_: u32;
    var phi_334_: bool;
    var local_2: bool;
    var phi_349_: bool;
    var local_3: bool;
    var phi_374_: bool;
    var phi_383_: vec3<f32>;
    var phi_388_: bool;
    var phi_409_: u32;
    var phi_410_: u32;
    var phi_433_: vec2<f32>;
    var phi_443_: vec2<f32>;
    var phi_444_: vec2<f32>;
    var phi_455_: vec2<f32>;
    var phi_456_: bool;
    var phi_458_: vec2<f32>;
    var phi_463_: vec4<f32>;
    var phi_466_: f32;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e55 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e56 = global;
    let _e57 = dpdxCoarse(_e55);
    let _e58 = dpdyCoarse(_e55);
    let _e61 = material.flags[0i];
    phi_102_ = true;
    if (_e61 != 2u) {
        phi_101_ = false;
        if !(_e56) {
            let _e66 = material.flags[1i];
            phi_101_ = (_e66 == 0u);
        }
        let _e69 = phi_101_;
        phi_102_ = _e69;
    }
    let _e71 = phi_102_;
    if _e71 {
        discard;
    }
    if (_e61 == 1u) {
        let _e75 = material.base_factor[3i];
        let _e78 = material.flags[3i];
        phi_466_ = _e75;
        if ((_e78 & 16u) == 0u) {
            let _e83 = material.flags[2i];
            let _e85 = (_e83 >> bitcast<u32>(8u));
            switch bitcast<i32>(0u) {
                default: {
                    if ((_e85 & 31u) == 0u) {
                        let _e89 = textureSampleGrad(base_image, material_sampler, _e55, _e57, _e58);
                        phi_463_ = _e89;
                        break;
                    }
                    let _e90 = textureDimensions(base_image, 0i);
                    switch bitcast<i32>(0u) {
                        default: {
                            let _e94 = (_e85 & 7u);
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e96 = (_e94 >= 3u);
                                    phi_141_ = false;
                                    local = _e96;
                                    local_2 = _e96;
                                    if _e96 {
                                        phi_141_ = (_e94 <= 5u);
                                    }
                                    let _e99 = phi_141_;
                                    let _e106 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e90.y - min(select(1u, 4u, _e99), _e90.y))), 0i).xy, 0i);
                                    let _e107 = (_e94 == 6u);
                                    local_1 = _e107;
                                    local_3 = _e107;
                                    if _e107 {
                                        phi_196_ = u32(clamp(_e106.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e112 = clamp(_e106.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_161_ = true;
                                    if (_e94 != 2u) {
                                        phi_161_ = (_e94 == 4u);
                                    }
                                    let _e116 = phi_161_;
                                    phi_170_ = _e112;
                                    if _e116 {
                                        phi_170_ = mix((_e112 * 12.92f), ((pow(_e112, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e112));
                                    }
                                    let _e124 = phi_170_;
                                    phi_175_ = true;
                                    if (_e94 != 3u) {
                                        phi_175_ = (_e94 == 4u);
                                    }
                                    let _e128 = phi_175_;
                                    if _e128 {
                                        let _e131 = vec3<u32>(round((_e124 * vec3<f32>(31f, 63f, 31f))));
                                        phi_196_ = (((_e131.x << bitcast<u32>(11u)) | (_e131.y << bitcast<u32>(5u))) | _e131.z);
                                        break;
                                    }
                                    let _e144 = vec2<u32>(round((_e124.xy * 255f)));
                                    phi_196_ = (_e144.x | (_e144.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e151 = phi_196_;
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e154 = local;
                                    phi_202_ = false;
                                    if _e154 {
                                        phi_202_ = (_e94 <= 5u);
                                    }
                                    let _e157 = phi_202_;
                                    let _e158 = select(1u, 4u, _e157);
                                    let _e169 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e158 % _e90.x)), bitcast<i32>((_e90.y - min((((_e158 / _e90.x) + 1u) * _e158), _e90.y))), 0i).xy, 0i);
                                    let _e171 = local_1;
                                    if _e171 {
                                        phi_261_ = u32(clamp(_e169.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e176 = clamp(_e169.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_226_ = true;
                                    if (_e94 != 2u) {
                                        phi_226_ = (_e94 == 4u);
                                    }
                                    let _e180 = phi_226_;
                                    phi_235_ = _e176;
                                    if _e180 {
                                        phi_235_ = mix((_e176 * 12.92f), ((pow(_e176, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e176));
                                    }
                                    let _e188 = phi_235_;
                                    phi_240_ = true;
                                    if (_e94 != 3u) {
                                        phi_240_ = (_e94 == 4u);
                                    }
                                    let _e192 = phi_240_;
                                    if _e192 {
                                        let _e195 = vec3<u32>(round((_e188 * vec3<f32>(31f, 63f, 31f))));
                                        phi_261_ = (((_e195.x << bitcast<u32>(11u)) | (_e195.y << bitcast<u32>(5u))) | _e195.z);
                                        break;
                                    }
                                    let _e208 = vec2<u32>(round((_e188.xy * 255f)));
                                    phi_261_ = (_e208.x | (_e208.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e215 = phi_261_;
                            let _e217 = max(vec2<u32>(_e151, _e215), vec2<u32>(1u, 1u));
                            let _e218 = vec2<f32>(_e217);
                            let _e219 = (_e57 * _e218);
                            let _e220 = (_e58 * _e218);
                            let _e229 = (_e85 & 8u);
                            if (_e229 != 0u) {
                                let _e232 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_286_ = fract(_e232);
                            } else {
                                let _e235 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_286_ = clamp(_e235, 0f, 1f);
                            }
                            let _e238 = phi_286_;
                            let _e239 = (_e85 & 16u);
                            if (_e239 != 0u) {
                                let _e242 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_298_ = fract(_e242);
                            } else {
                                let _e245 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_298_ = clamp(_e245, 0f, 1f);
                            }
                            let _e248 = phi_298_;
                            let _e249 = vec2<f32>(_e238, _e248);
                            phi_308_ = ((_e217 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                            phi_311_ = 2u;
                            phi_313_ = 0u;
                            loop {
                                let _e258 = phi_308_;
                                let _e260 = phi_311_;
                                let _e262 = phi_313_;
                                phi_455_ = vec2<f32>();
                                phi_456_ = false;
                                if (_e262 <= 10u) {
                                    let _e265 = all((_e258 == vec2<u32>(1u, 1u)));
                                    if select(true, _e265, (_e262 < u32(clamp((0.5f * log2(max(1f, max(dot(_e219, _e219), dot(_e220, _e220))))), 0f, 10f)))) {
                                        let _e269 = (vec2(_e262) & vec2<u32>(31u, 31u));
                                        let _e272 = max((_e217 >> bitcast<vec2<u32>>(_e269)), vec2<u32>(1u, 1u));
                                        let _e274 = (_e249 * vec2<f32>(_e272));
                                        let _e276 = ((min(vec2<u32>((_e249 * _e218)), (_e217 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e269));
                                        phi_334_ = false;
                                        if _e265 {
                                            phi_334_ = (_e94 != 6u);
                                        }
                                        let _e279 = phi_334_;
                                        if _e279 {
                                            phi_410_ = 1u;
                                        } else {
                                            switch bitcast<i32>(0u) {
                                                default: {
                                                    let _e288 = local_2;
                                                    phi_349_ = false;
                                                    if _e288 {
                                                        phi_349_ = (_e94 <= 5u);
                                                    }
                                                    let _e291 = phi_349_;
                                                    let _e292 = select(1u, 4u, _e291);
                                                    let _e293 = (((_e260 + (_e276.y * _e258.x)) + _e276.x) * _e292);
                                                    let _e304 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e293 % _e90.x)), bitcast<i32>((_e90.y - min((((_e293 / _e90.x) + 1u) * _e292), _e90.y))), 0i).xy, 0i);
                                                    let _e306 = local_3;
                                                    if _e306 {
                                                        phi_409_ = u32(clamp(_e304.x, 0f, 65535f));
                                                        break;
                                                    }
                                                    let _e311 = clamp(_e304.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                    phi_374_ = true;
                                                    if (_e94 != 2u) {
                                                        phi_374_ = (_e94 == 4u);
                                                    }
                                                    let _e315 = phi_374_;
                                                    phi_383_ = _e311;
                                                    if _e315 {
                                                        phi_383_ = mix((_e311 * 12.92f), ((pow(_e311, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e311));
                                                    }
                                                    let _e323 = phi_383_;
                                                    phi_388_ = true;
                                                    if (_e94 != 3u) {
                                                        phi_388_ = (_e94 == 4u);
                                                    }
                                                    let _e327 = phi_388_;
                                                    if _e327 {
                                                        let _e330 = vec3<u32>(round((_e323 * vec3<f32>(31f, 63f, 31f))));
                                                        phi_409_ = (((_e330.x << bitcast<u32>(11u)) | (_e330.y << bitcast<u32>(5u))) | _e330.z);
                                                        break;
                                                    }
                                                    let _e343 = vec2<u32>(round((_e323.xy * 255f)));
                                                    phi_409_ = (_e343.x | (_e343.y << bitcast<u32>(8u)));
                                                    break;
                                                }
                                            }
                                            let _e350 = phi_409_;
                                            phi_410_ = _e350;
                                        }
                                        let _e352 = phi_410_;
                                        if (_e352 != 0u) {
                                            let _e355 = max((_e90.x / 128u), 1u);
                                            let _e356 = (_e352 - 1u);
                                            phi_444_ = _e274;
                                            if (_e94 != 6u) {
                                                phi_433_ = _e274;
                                                if (_e229 == 0u) {
                                                    phi_433_ = vec2<f32>(clamp(_e274.x, 0.5f, (f32(_e272.x) - 0.5f)), _e274.y);
                                                }
                                                let _e372 = phi_433_;
                                                phi_443_ = _e372;
                                                if (_e239 == 0u) {
                                                    phi_443_ = vec2<f32>(_e372.x, clamp(_e372.y, 0.5f, (f32(_e272.y) - 0.5f)));
                                                }
                                                let _e383 = phi_443_;
                                                phi_444_ = _e383;
                                            }
                                            let _e385 = phi_444_;
                                            phi_455_ = ((vec2<f32>(((vec2<u32>((_e356 % _e355), (_e356 / _e355)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e385) - vec2<f32>((_e276 * vec2<u32>(120u, 120u))));
                                            phi_456_ = true;
                                            break;
                                        }
                                    }
                                    local_4 = ((_e258 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                    local_5 = (_e260 + (_e258.x * _e258.y));
                                    continue;
                                } else {
                                    break;
                                }
                                continuing {
                                    let _e438 = local_4;
                                    phi_308_ = _e438;
                                    let _e441 = local_5;
                                    phi_311_ = _e441;
                                    phi_313_ = (_e262 + 1u);
                                }
                            }
                            let _e401 = phi_455_;
                            let _e403 = phi_456_;
                            phi_458_ = _e401;
                            if _e403 {
                                break;
                            }
                            phi_458_ = vec2<f32>(4.5f, 4.5f);
                            break;
                        }
                    }
                    let _e405 = phi_458_;
                    let _e408 = textureSampleLevel(base_image, material_sampler, (_e405 / vec2<f32>(_e90)), 0f);
                    phi_463_ = _e408;
                    break;
                }
            }
            let _e410 = phi_463_;
            phi_466_ = (_e75 * _e410.w);
        }
        let _e414 = phi_466_;
        let _e418 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp(_e414, 0f, 1f) < _e418) {
            discard;
        }
    }
    return;
}

@fragment
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec2<f32>, @builtin(front_facing) param: bool) {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    global = param;
    main_1();
}
