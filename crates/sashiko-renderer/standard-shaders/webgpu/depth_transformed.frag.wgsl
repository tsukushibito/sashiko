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
var<private> in_u002e_var_u002e_TEXCOORD1_1: u32;
var<private> global: vec4<f32>;
var<private> global_1: bool;

fn main_1() {
    var phi_116_: bool;
    var phi_117_: bool;
    var phi_156_: bool;
    var phi_176_: bool;
    var phi_185_: vec3<f32>;
    var phi_190_: bool;
    var phi_211_: u32;
    var local: bool;
    var phi_217_: bool;
    var local_1: bool;
    var phi_241_: bool;
    var phi_250_: vec3<f32>;
    var phi_255_: bool;
    var phi_276_: u32;
    var phi_301_: f32;
    var phi_313_: f32;
    var phi_323_: vec2<u32>;
    var phi_326_: u32;
    var phi_328_: u32;
    var phi_349_: bool;
    var local_2: bool;
    var phi_364_: bool;
    var local_3: bool;
    var phi_389_: bool;
    var phi_398_: vec3<f32>;
    var phi_403_: bool;
    var phi_424_: u32;
    var phi_425_: u32;
    var phi_448_: vec2<f32>;
    var phi_458_: vec2<f32>;
    var phi_459_: vec2<f32>;
    var phi_470_: vec2<f32>;
    var phi_471_: bool;
    var phi_473_: vec2<f32>;
    var phi_478_: vec4<f32>;
    var phi_481_: f32;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e64 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e65 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e66 = global;
    let _e67 = global_1;
    let _e70 = dpdxCoarse(_e64);
    let _e71 = dpdyCoarse(_e64);
    let _e74 = material.flags[0i];
    phi_117_ = true;
    if (_e74 != 2u) {
        phi_116_ = false;
        if (_e67 == ((_e65 & 1u) != 0u)) {
            let _e79 = material.flags[1i];
            phi_116_ = (_e79 == 0u);
        }
        let _e82 = phi_116_;
        phi_117_ = _e82;
    }
    let _e84 = phi_117_;
    if _e84 {
        discard;
    }
    if (_e74 == 1u) {
        let _e88 = material.base_factor[3i];
        let _e91 = material.flags[3i];
        phi_481_ = _e88;
        if ((_e91 & 16u) == 0u) {
            let _e96 = material.flags[2i];
            let _e98 = (_e96 >> bitcast<u32>(8u));
            switch bitcast<i32>(0u) {
                default: {
                    if ((_e98 & 31u) == 0u) {
                        let _e102 = textureSampleGrad(base_image, material_sampler, _e64, _e70, _e71);
                        phi_478_ = _e102;
                        break;
                    }
                    let _e103 = textureDimensions(base_image, 0i);
                    switch bitcast<i32>(0u) {
                        default: {
                            let _e107 = (_e98 & 7u);
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e109 = (_e107 >= 3u);
                                    phi_156_ = false;
                                    local = _e109;
                                    local_2 = _e109;
                                    if _e109 {
                                        phi_156_ = (_e107 <= 5u);
                                    }
                                    let _e112 = phi_156_;
                                    let _e119 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e103.y - min(select(1u, 4u, _e112), _e103.y))), 0i).xy, 0i);
                                    let _e120 = (_e107 == 6u);
                                    local_1 = _e120;
                                    local_3 = _e120;
                                    if _e120 {
                                        phi_211_ = u32(clamp(_e119.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e125 = clamp(_e119.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_176_ = true;
                                    if (_e107 != 2u) {
                                        phi_176_ = (_e107 == 4u);
                                    }
                                    let _e129 = phi_176_;
                                    phi_185_ = _e125;
                                    if _e129 {
                                        phi_185_ = mix((_e125 * 12.92f), ((pow(_e125, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e125));
                                    }
                                    let _e137 = phi_185_;
                                    phi_190_ = true;
                                    if (_e107 != 3u) {
                                        phi_190_ = (_e107 == 4u);
                                    }
                                    let _e141 = phi_190_;
                                    if _e141 {
                                        let _e144 = vec3<u32>(round((_e137 * vec3<f32>(31f, 63f, 31f))));
                                        phi_211_ = (((_e144.x << bitcast<u32>(11u)) | (_e144.y << bitcast<u32>(5u))) | _e144.z);
                                        break;
                                    }
                                    let _e157 = vec2<u32>(round((_e137.xy * 255f)));
                                    phi_211_ = (_e157.x | (_e157.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e164 = phi_211_;
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e167 = local;
                                    phi_217_ = false;
                                    if _e167 {
                                        phi_217_ = (_e107 <= 5u);
                                    }
                                    let _e170 = phi_217_;
                                    let _e171 = select(1u, 4u, _e170);
                                    let _e182 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e171 % _e103.x)), bitcast<i32>((_e103.y - min((((_e171 / _e103.x) + 1u) * _e171), _e103.y))), 0i).xy, 0i);
                                    let _e184 = local_1;
                                    if _e184 {
                                        phi_276_ = u32(clamp(_e182.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e189 = clamp(_e182.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_241_ = true;
                                    if (_e107 != 2u) {
                                        phi_241_ = (_e107 == 4u);
                                    }
                                    let _e193 = phi_241_;
                                    phi_250_ = _e189;
                                    if _e193 {
                                        phi_250_ = mix((_e189 * 12.92f), ((pow(_e189, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e189));
                                    }
                                    let _e201 = phi_250_;
                                    phi_255_ = true;
                                    if (_e107 != 3u) {
                                        phi_255_ = (_e107 == 4u);
                                    }
                                    let _e205 = phi_255_;
                                    if _e205 {
                                        let _e208 = vec3<u32>(round((_e201 * vec3<f32>(31f, 63f, 31f))));
                                        phi_276_ = (((_e208.x << bitcast<u32>(11u)) | (_e208.y << bitcast<u32>(5u))) | _e208.z);
                                        break;
                                    }
                                    let _e221 = vec2<u32>(round((_e201.xy * 255f)));
                                    phi_276_ = (_e221.x | (_e221.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e228 = phi_276_;
                            let _e230 = max(vec2<u32>(_e164, _e228), vec2<u32>(1u, 1u));
                            let _e231 = vec2<f32>(_e230);
                            let _e232 = (_e70 * _e231);
                            let _e233 = (_e71 * _e231);
                            let _e242 = (_e98 & 8u);
                            if (_e242 != 0u) {
                                let _e245 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_301_ = fract(_e245);
                            } else {
                                let _e248 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_301_ = clamp(_e248, 0f, 1f);
                            }
                            let _e251 = phi_301_;
                            let _e252 = (_e98 & 16u);
                            if (_e252 != 0u) {
                                let _e255 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_313_ = fract(_e255);
                            } else {
                                let _e258 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_313_ = clamp(_e258, 0f, 1f);
                            }
                            let _e261 = phi_313_;
                            let _e262 = vec2<f32>(_e251, _e261);
                            phi_323_ = ((_e230 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                            phi_326_ = 2u;
                            phi_328_ = 0u;
                            loop {
                                let _e271 = phi_323_;
                                let _e273 = phi_326_;
                                let _e275 = phi_328_;
                                phi_470_ = vec2<f32>();
                                phi_471_ = false;
                                if (_e275 <= 10u) {
                                    let _e278 = all((_e271 == vec2<u32>(1u, 1u)));
                                    if select(true, _e278, (_e275 < u32(clamp((0.5f * log2(max(1f, max(dot(_e232, _e232), dot(_e233, _e233))))), 0f, 10f)))) {
                                        let _e282 = (vec2(_e275) & vec2<u32>(31u, 31u));
                                        let _e285 = max((_e230 >> bitcast<vec2<u32>>(_e282)), vec2<u32>(1u, 1u));
                                        let _e287 = (_e262 * vec2<f32>(_e285));
                                        let _e289 = ((min(vec2<u32>((_e262 * _e231)), (_e230 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e282));
                                        phi_349_ = false;
                                        if _e278 {
                                            phi_349_ = (_e107 != 6u);
                                        }
                                        let _e292 = phi_349_;
                                        if _e292 {
                                            phi_425_ = 1u;
                                        } else {
                                            switch bitcast<i32>(0u) {
                                                default: {
                                                    let _e301 = local_2;
                                                    phi_364_ = false;
                                                    if _e301 {
                                                        phi_364_ = (_e107 <= 5u);
                                                    }
                                                    let _e304 = phi_364_;
                                                    let _e305 = select(1u, 4u, _e304);
                                                    let _e306 = (((_e273 + (_e289.y * _e271.x)) + _e289.x) * _e305);
                                                    let _e317 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e306 % _e103.x)), bitcast<i32>((_e103.y - min((((_e306 / _e103.x) + 1u) * _e305), _e103.y))), 0i).xy, 0i);
                                                    let _e319 = local_3;
                                                    if _e319 {
                                                        phi_424_ = u32(clamp(_e317.x, 0f, 65535f));
                                                        break;
                                                    }
                                                    let _e324 = clamp(_e317.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                    phi_389_ = true;
                                                    if (_e107 != 2u) {
                                                        phi_389_ = (_e107 == 4u);
                                                    }
                                                    let _e328 = phi_389_;
                                                    phi_398_ = _e324;
                                                    if _e328 {
                                                        phi_398_ = mix((_e324 * 12.92f), ((pow(_e324, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e324));
                                                    }
                                                    let _e336 = phi_398_;
                                                    phi_403_ = true;
                                                    if (_e107 != 3u) {
                                                        phi_403_ = (_e107 == 4u);
                                                    }
                                                    let _e340 = phi_403_;
                                                    if _e340 {
                                                        let _e343 = vec3<u32>(round((_e336 * vec3<f32>(31f, 63f, 31f))));
                                                        phi_424_ = (((_e343.x << bitcast<u32>(11u)) | (_e343.y << bitcast<u32>(5u))) | _e343.z);
                                                        break;
                                                    }
                                                    let _e356 = vec2<u32>(round((_e336.xy * 255f)));
                                                    phi_424_ = (_e356.x | (_e356.y << bitcast<u32>(8u)));
                                                    break;
                                                }
                                            }
                                            let _e363 = phi_424_;
                                            phi_425_ = _e363;
                                        }
                                        let _e365 = phi_425_;
                                        if (_e365 != 0u) {
                                            let _e368 = max((_e103.x / 128u), 1u);
                                            let _e369 = (_e365 - 1u);
                                            phi_459_ = _e287;
                                            if (_e107 != 6u) {
                                                phi_448_ = _e287;
                                                if (_e242 == 0u) {
                                                    phi_448_ = vec2<f32>(clamp(_e287.x, 0.5f, (f32(_e285.x) - 0.5f)), _e287.y);
                                                }
                                                let _e385 = phi_448_;
                                                phi_458_ = _e385;
                                                if (_e252 == 0u) {
                                                    phi_458_ = vec2<f32>(_e385.x, clamp(_e385.y, 0.5f, (f32(_e285.y) - 0.5f)));
                                                }
                                                let _e396 = phi_458_;
                                                phi_459_ = _e396;
                                            }
                                            let _e398 = phi_459_;
                                            phi_470_ = ((vec2<f32>(((vec2<u32>((_e369 % _e368), (_e369 / _e368)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e398) - vec2<f32>((_e289 * vec2<u32>(120u, 120u))));
                                            phi_471_ = true;
                                            break;
                                        }
                                    }
                                    local_4 = ((_e271 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                    local_5 = (_e273 + (_e271.x * _e271.y));
                                    continue;
                                } else {
                                    break;
                                }
                                continuing {
                                    let _e467 = local_4;
                                    phi_323_ = _e467;
                                    let _e470 = local_5;
                                    phi_326_ = _e470;
                                    phi_328_ = (_e275 + 1u);
                                }
                            }
                            let _e414 = phi_470_;
                            let _e416 = phi_471_;
                            phi_473_ = _e414;
                            if _e416 {
                                break;
                            }
                            phi_473_ = vec2<f32>(4.5f, 4.5f);
                            break;
                        }
                    }
                    let _e418 = phi_473_;
                    let _e421 = textureSampleLevel(base_image, material_sampler, (_e418 / vec2<f32>(_e103)), 0f);
                    phi_478_ = _e421;
                    break;
                }
            }
            let _e423 = phi_478_;
            phi_481_ = (_e88 * _e423.w);
        }
        let _e427 = phi_481_;
        let _e431 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp(_e427, 0f, 1f) < _e431) {
            discard;
        }
    }
    let _e435 = (_e65 >> bitcast<u32>(1u));
    if (_e435 != 0u) {
        if ((fract((52.982f * fract(dot(floor(_e66.xy), vec2<f32>(0.06711f, 0.00584f))))) < (f32((_e435 & 255u)) * 0.003921569f)) == ((_e435 & 256u) != 0u)) {
            discard;
        }
    }
    return;
}

@fragment
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec2<f32>, @location(1) @interpolate(flat) in_u002e_var_u002e_TEXCOORD1_: u32, @builtin(position) param: vec4<f32>, @builtin(front_facing) param_1: bool) {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    in_u002e_var_u002e_TEXCOORD1_1 = in_u002e_var_u002e_TEXCOORD1_;
    global = param;
    global_1 = param_1;
    main_1();
}
