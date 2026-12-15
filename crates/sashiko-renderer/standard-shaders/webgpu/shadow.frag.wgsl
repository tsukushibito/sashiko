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
    var phi_135_: bool;
    var phi_155_: bool;
    var phi_164_: vec3<f32>;
    var phi_169_: bool;
    var phi_190_: u32;
    var local: bool;
    var phi_196_: bool;
    var local_1: bool;
    var phi_220_: bool;
    var phi_229_: vec3<f32>;
    var phi_234_: bool;
    var phi_255_: u32;
    var phi_280_: f32;
    var phi_292_: f32;
    var phi_302_: vec2<u32>;
    var phi_305_: u32;
    var phi_307_: u32;
    var phi_328_: bool;
    var local_2: bool;
    var phi_343_: bool;
    var local_3: bool;
    var phi_368_: bool;
    var phi_377_: vec3<f32>;
    var phi_382_: bool;
    var phi_403_: u32;
    var phi_404_: u32;
    var phi_427_: vec2<f32>;
    var phi_437_: vec2<f32>;
    var phi_438_: vec2<f32>;
    var phi_449_: vec2<f32>;
    var phi_450_: bool;
    var phi_452_: vec2<f32>;
    var phi_457_: vec4<f32>;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e55 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e56 = global;
    let _e57 = dpdx(_e55);
    let _e58 = dpdy(_e55);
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
        let _e78 = material.flags[2i];
        let _e80 = (_e78 >> bitcast<u32>(8u));
        switch bitcast<i32>(0u) {
            default: {
                if ((_e80 & 31u) == 0u) {
                    let _e84 = textureSampleGrad(base_image, material_sampler, _e55, _e57, _e58);
                    phi_457_ = _e84;
                    break;
                }
                let _e85 = textureDimensions(base_image, 0i);
                switch bitcast<i32>(0u) {
                    default: {
                        let _e89 = (_e80 & 7u);
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e91 = (_e89 >= 3u);
                                phi_135_ = false;
                                local = _e91;
                                local_2 = _e91;
                                if _e91 {
                                    phi_135_ = (_e89 <= 5u);
                                }
                                let _e94 = phi_135_;
                                let _e101 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e85.y - min(select(1u, 4u, _e94), _e85.y))), 0i).xy, 0i);
                                let _e102 = (_e89 == 6u);
                                local_1 = _e102;
                                local_3 = _e102;
                                if _e102 {
                                    phi_190_ = u32(clamp(_e101.x, 0f, 65535f));
                                    break;
                                }
                                let _e107 = clamp(_e101.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_155_ = true;
                                if (_e89 != 2u) {
                                    phi_155_ = (_e89 == 4u);
                                }
                                let _e111 = phi_155_;
                                phi_164_ = _e107;
                                if _e111 {
                                    phi_164_ = mix((_e107 * 12.92f), ((pow(_e107, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e107));
                                }
                                let _e119 = phi_164_;
                                phi_169_ = true;
                                if (_e89 != 3u) {
                                    phi_169_ = (_e89 == 4u);
                                }
                                let _e123 = phi_169_;
                                if _e123 {
                                    let _e126 = vec3<u32>(round((_e119 * vec3<f32>(31f, 63f, 31f))));
                                    phi_190_ = (((_e126.x << bitcast<u32>(11u)) | (_e126.y << bitcast<u32>(5u))) | _e126.z);
                                    break;
                                }
                                let _e139 = vec2<u32>(round((_e119.xy * 255f)));
                                phi_190_ = (_e139.x | (_e139.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e146 = phi_190_;
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e149 = local;
                                phi_196_ = false;
                                if _e149 {
                                    phi_196_ = (_e89 <= 5u);
                                }
                                let _e152 = phi_196_;
                                let _e153 = select(1u, 4u, _e152);
                                let _e164 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e153 % _e85.x)), bitcast<i32>((_e85.y - min((((_e153 / _e85.x) + 1u) * _e153), _e85.y))), 0i).xy, 0i);
                                let _e166 = local_1;
                                if _e166 {
                                    phi_255_ = u32(clamp(_e164.x, 0f, 65535f));
                                    break;
                                }
                                let _e171 = clamp(_e164.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_220_ = true;
                                if (_e89 != 2u) {
                                    phi_220_ = (_e89 == 4u);
                                }
                                let _e175 = phi_220_;
                                phi_229_ = _e171;
                                if _e175 {
                                    phi_229_ = mix((_e171 * 12.92f), ((pow(_e171, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e171));
                                }
                                let _e183 = phi_229_;
                                phi_234_ = true;
                                if (_e89 != 3u) {
                                    phi_234_ = (_e89 == 4u);
                                }
                                let _e187 = phi_234_;
                                if _e187 {
                                    let _e190 = vec3<u32>(round((_e183 * vec3<f32>(31f, 63f, 31f))));
                                    phi_255_ = (((_e190.x << bitcast<u32>(11u)) | (_e190.y << bitcast<u32>(5u))) | _e190.z);
                                    break;
                                }
                                let _e203 = vec2<u32>(round((_e183.xy * 255f)));
                                phi_255_ = (_e203.x | (_e203.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e210 = phi_255_;
                        let _e212 = max(vec2<u32>(_e146, _e210), vec2<u32>(1u, 1u));
                        let _e213 = vec2<f32>(_e212);
                        let _e214 = (_e57 * _e213);
                        let _e215 = (_e58 * _e213);
                        let _e224 = (_e80 & 8u);
                        if (_e224 != 0u) {
                            let _e227 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_280_ = fract(_e227);
                        } else {
                            let _e230 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_280_ = clamp(_e230, 0f, 1f);
                        }
                        let _e233 = phi_280_;
                        let _e234 = (_e80 & 16u);
                        if (_e234 != 0u) {
                            let _e237 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_292_ = fract(_e237);
                        } else {
                            let _e240 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_292_ = clamp(_e240, 0f, 1f);
                        }
                        let _e243 = phi_292_;
                        let _e244 = vec2<f32>(_e233, _e243);
                        phi_302_ = ((_e212 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                        phi_305_ = 2u;
                        phi_307_ = 0u;
                        loop {
                            let _e253 = phi_302_;
                            let _e255 = phi_305_;
                            let _e257 = phi_307_;
                            phi_449_ = vec2<f32>();
                            phi_450_ = false;
                            if (_e257 <= 10u) {
                                let _e260 = all((_e253 == vec2<u32>(1u, 1u)));
                                if select(true, _e260, (_e257 < u32(clamp((0.5f * log2(max(1f, max(dot(_e214, _e214), dot(_e215, _e215))))), 0f, 10f)))) {
                                    let _e264 = (vec2(_e257) & vec2<u32>(31u, 31u));
                                    let _e267 = max((_e212 >> bitcast<vec2<u32>>(_e264)), vec2<u32>(1u, 1u));
                                    let _e269 = (_e244 * vec2<f32>(_e267));
                                    let _e271 = ((min(vec2<u32>((_e244 * _e213)), (_e212 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e264));
                                    phi_328_ = false;
                                    if _e260 {
                                        phi_328_ = (_e89 != 6u);
                                    }
                                    let _e274 = phi_328_;
                                    if _e274 {
                                        phi_404_ = 1u;
                                    } else {
                                        switch bitcast<i32>(0u) {
                                            default: {
                                                let _e283 = local_2;
                                                phi_343_ = false;
                                                if _e283 {
                                                    phi_343_ = (_e89 <= 5u);
                                                }
                                                let _e286 = phi_343_;
                                                let _e287 = select(1u, 4u, _e286);
                                                let _e288 = (((_e255 + (_e271.y * _e253.x)) + _e271.x) * _e287);
                                                let _e299 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e288 % _e85.x)), bitcast<i32>((_e85.y - min((((_e288 / _e85.x) + 1u) * _e287), _e85.y))), 0i).xy, 0i);
                                                let _e301 = local_3;
                                                if _e301 {
                                                    phi_403_ = u32(clamp(_e299.x, 0f, 65535f));
                                                    break;
                                                }
                                                let _e306 = clamp(_e299.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                phi_368_ = true;
                                                if (_e89 != 2u) {
                                                    phi_368_ = (_e89 == 4u);
                                                }
                                                let _e310 = phi_368_;
                                                phi_377_ = _e306;
                                                if _e310 {
                                                    phi_377_ = mix((_e306 * 12.92f), ((pow(_e306, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e306));
                                                }
                                                let _e318 = phi_377_;
                                                phi_382_ = true;
                                                if (_e89 != 3u) {
                                                    phi_382_ = (_e89 == 4u);
                                                }
                                                let _e322 = phi_382_;
                                                if _e322 {
                                                    let _e325 = vec3<u32>(round((_e318 * vec3<f32>(31f, 63f, 31f))));
                                                    phi_403_ = (((_e325.x << bitcast<u32>(11u)) | (_e325.y << bitcast<u32>(5u))) | _e325.z);
                                                    break;
                                                }
                                                let _e338 = vec2<u32>(round((_e318.xy * 255f)));
                                                phi_403_ = (_e338.x | (_e338.y << bitcast<u32>(8u)));
                                                break;
                                            }
                                        }
                                        let _e345 = phi_403_;
                                        phi_404_ = _e345;
                                    }
                                    let _e347 = phi_404_;
                                    if (_e347 != 0u) {
                                        let _e350 = max((_e85.x / 128u), 1u);
                                        let _e351 = (_e347 - 1u);
                                        phi_438_ = _e269;
                                        if (_e89 != 6u) {
                                            phi_427_ = _e269;
                                            if (_e224 == 0u) {
                                                phi_427_ = vec2<f32>(clamp(_e269.x, 0.5f, (f32(_e267.x) - 0.5f)), _e269.y);
                                            }
                                            let _e367 = phi_427_;
                                            phi_437_ = _e367;
                                            if (_e234 == 0u) {
                                                phi_437_ = vec2<f32>(_e367.x, clamp(_e367.y, 0.5f, (f32(_e267.y) - 0.5f)));
                                            }
                                            let _e378 = phi_437_;
                                            phi_438_ = _e378;
                                        }
                                        let _e380 = phi_438_;
                                        phi_449_ = ((vec2<f32>(((vec2<u32>((_e351 % _e350), (_e351 / _e350)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e380) - vec2<f32>((_e271 * vec2<u32>(120u, 120u))));
                                        phi_450_ = true;
                                        break;
                                    }
                                }
                                local_4 = ((_e253 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                local_5 = (_e255 + (_e253.x * _e253.y));
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e431 = local_4;
                                phi_302_ = _e431;
                                let _e434 = local_5;
                                phi_305_ = _e434;
                                phi_307_ = (_e257 + 1u);
                            }
                        }
                        let _e396 = phi_449_;
                        let _e398 = phi_450_;
                        phi_452_ = _e396;
                        if _e398 {
                            break;
                        }
                        phi_452_ = vec2<f32>(4.5f, 4.5f);
                        break;
                    }
                }
                let _e400 = phi_452_;
                let _e403 = textureSampleLevel(base_image, material_sampler, (_e400 / vec2<f32>(_e85)), 0f);
                phi_457_ = _e403;
                break;
            }
        }
        let _e405 = phi_457_;
        let _e411 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp((_e75 * _e405.w), 0f, 1f) < _e411) {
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
