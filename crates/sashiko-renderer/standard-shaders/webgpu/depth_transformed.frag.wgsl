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
    var phi_150_: bool;
    var phi_170_: bool;
    var phi_179_: vec3<f32>;
    var phi_184_: bool;
    var phi_205_: u32;
    var local: bool;
    var phi_211_: bool;
    var local_1: bool;
    var phi_235_: bool;
    var phi_244_: vec3<f32>;
    var phi_249_: bool;
    var phi_270_: u32;
    var phi_295_: f32;
    var phi_307_: f32;
    var phi_317_: vec2<u32>;
    var phi_320_: u32;
    var phi_322_: u32;
    var phi_343_: bool;
    var local_2: bool;
    var phi_358_: bool;
    var local_3: bool;
    var phi_383_: bool;
    var phi_392_: vec3<f32>;
    var phi_397_: bool;
    var phi_418_: u32;
    var phi_419_: u32;
    var phi_442_: vec2<f32>;
    var phi_452_: vec2<f32>;
    var phi_453_: vec2<f32>;
    var phi_464_: vec2<f32>;
    var phi_465_: bool;
    var phi_467_: vec2<f32>;
    var phi_472_: vec4<f32>;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e64 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e65 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e66 = global;
    let _e67 = global_1;
    let _e70 = dpdx(_e64);
    let _e71 = dpdy(_e64);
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
        let _e91 = material.flags[2i];
        let _e93 = (_e91 >> bitcast<u32>(8u));
        switch bitcast<i32>(0u) {
            default: {
                if ((_e93 & 31u) == 0u) {
                    let _e97 = textureSampleGrad(base_image, material_sampler, _e64, _e70, _e71);
                    phi_472_ = _e97;
                    break;
                }
                let _e98 = textureDimensions(base_image, 0i);
                switch bitcast<i32>(0u) {
                    default: {
                        let _e102 = (_e93 & 7u);
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e104 = (_e102 >= 3u);
                                phi_150_ = false;
                                local = _e104;
                                local_2 = _e104;
                                if _e104 {
                                    phi_150_ = (_e102 <= 5u);
                                }
                                let _e107 = phi_150_;
                                let _e114 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e98.y - min(select(1u, 4u, _e107), _e98.y))), 0i).xy, 0i);
                                let _e115 = (_e102 == 6u);
                                local_1 = _e115;
                                local_3 = _e115;
                                if _e115 {
                                    phi_205_ = u32(clamp(_e114.x, 0f, 65535f));
                                    break;
                                }
                                let _e120 = clamp(_e114.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_170_ = true;
                                if (_e102 != 2u) {
                                    phi_170_ = (_e102 == 4u);
                                }
                                let _e124 = phi_170_;
                                phi_179_ = _e120;
                                if _e124 {
                                    phi_179_ = mix((_e120 * 12.92f), ((pow(_e120, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e120));
                                }
                                let _e132 = phi_179_;
                                phi_184_ = true;
                                if (_e102 != 3u) {
                                    phi_184_ = (_e102 == 4u);
                                }
                                let _e136 = phi_184_;
                                if _e136 {
                                    let _e139 = vec3<u32>(round((_e132 * vec3<f32>(31f, 63f, 31f))));
                                    phi_205_ = (((_e139.x << bitcast<u32>(11u)) | (_e139.y << bitcast<u32>(5u))) | _e139.z);
                                    break;
                                }
                                let _e152 = vec2<u32>(round((_e132.xy * 255f)));
                                phi_205_ = (_e152.x | (_e152.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e159 = phi_205_;
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e162 = local;
                                phi_211_ = false;
                                if _e162 {
                                    phi_211_ = (_e102 <= 5u);
                                }
                                let _e165 = phi_211_;
                                let _e166 = select(1u, 4u, _e165);
                                let _e177 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e166 % _e98.x)), bitcast<i32>((_e98.y - min((((_e166 / _e98.x) + 1u) * _e166), _e98.y))), 0i).xy, 0i);
                                let _e179 = local_1;
                                if _e179 {
                                    phi_270_ = u32(clamp(_e177.x, 0f, 65535f));
                                    break;
                                }
                                let _e184 = clamp(_e177.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_235_ = true;
                                if (_e102 != 2u) {
                                    phi_235_ = (_e102 == 4u);
                                }
                                let _e188 = phi_235_;
                                phi_244_ = _e184;
                                if _e188 {
                                    phi_244_ = mix((_e184 * 12.92f), ((pow(_e184, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e184));
                                }
                                let _e196 = phi_244_;
                                phi_249_ = true;
                                if (_e102 != 3u) {
                                    phi_249_ = (_e102 == 4u);
                                }
                                let _e200 = phi_249_;
                                if _e200 {
                                    let _e203 = vec3<u32>(round((_e196 * vec3<f32>(31f, 63f, 31f))));
                                    phi_270_ = (((_e203.x << bitcast<u32>(11u)) | (_e203.y << bitcast<u32>(5u))) | _e203.z);
                                    break;
                                }
                                let _e216 = vec2<u32>(round((_e196.xy * 255f)));
                                phi_270_ = (_e216.x | (_e216.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e223 = phi_270_;
                        let _e225 = max(vec2<u32>(_e159, _e223), vec2<u32>(1u, 1u));
                        let _e226 = vec2<f32>(_e225);
                        let _e227 = (_e70 * _e226);
                        let _e228 = (_e71 * _e226);
                        let _e237 = (_e93 & 8u);
                        if (_e237 != 0u) {
                            let _e240 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_295_ = fract(_e240);
                        } else {
                            let _e243 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_295_ = clamp(_e243, 0f, 1f);
                        }
                        let _e246 = phi_295_;
                        let _e247 = (_e93 & 16u);
                        if (_e247 != 0u) {
                            let _e250 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_307_ = fract(_e250);
                        } else {
                            let _e253 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_307_ = clamp(_e253, 0f, 1f);
                        }
                        let _e256 = phi_307_;
                        let _e257 = vec2<f32>(_e246, _e256);
                        phi_317_ = ((_e225 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                        phi_320_ = 2u;
                        phi_322_ = 0u;
                        loop {
                            let _e266 = phi_317_;
                            let _e268 = phi_320_;
                            let _e270 = phi_322_;
                            phi_464_ = vec2<f32>();
                            phi_465_ = false;
                            if (_e270 <= 10u) {
                                let _e273 = all((_e266 == vec2<u32>(1u, 1u)));
                                if select(true, _e273, (_e270 < u32(clamp((0.5f * log2(max(1f, max(dot(_e227, _e227), dot(_e228, _e228))))), 0f, 10f)))) {
                                    let _e277 = (vec2(_e270) & vec2<u32>(31u, 31u));
                                    let _e280 = max((_e225 >> bitcast<vec2<u32>>(_e277)), vec2<u32>(1u, 1u));
                                    let _e282 = (_e257 * vec2<f32>(_e280));
                                    let _e284 = ((min(vec2<u32>((_e257 * _e226)), (_e225 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e277));
                                    phi_343_ = false;
                                    if _e273 {
                                        phi_343_ = (_e102 != 6u);
                                    }
                                    let _e287 = phi_343_;
                                    if _e287 {
                                        phi_419_ = 1u;
                                    } else {
                                        switch bitcast<i32>(0u) {
                                            default: {
                                                let _e296 = local_2;
                                                phi_358_ = false;
                                                if _e296 {
                                                    phi_358_ = (_e102 <= 5u);
                                                }
                                                let _e299 = phi_358_;
                                                let _e300 = select(1u, 4u, _e299);
                                                let _e301 = (((_e268 + (_e284.y * _e266.x)) + _e284.x) * _e300);
                                                let _e312 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e301 % _e98.x)), bitcast<i32>((_e98.y - min((((_e301 / _e98.x) + 1u) * _e300), _e98.y))), 0i).xy, 0i);
                                                let _e314 = local_3;
                                                if _e314 {
                                                    phi_418_ = u32(clamp(_e312.x, 0f, 65535f));
                                                    break;
                                                }
                                                let _e319 = clamp(_e312.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                phi_383_ = true;
                                                if (_e102 != 2u) {
                                                    phi_383_ = (_e102 == 4u);
                                                }
                                                let _e323 = phi_383_;
                                                phi_392_ = _e319;
                                                if _e323 {
                                                    phi_392_ = mix((_e319 * 12.92f), ((pow(_e319, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e319));
                                                }
                                                let _e331 = phi_392_;
                                                phi_397_ = true;
                                                if (_e102 != 3u) {
                                                    phi_397_ = (_e102 == 4u);
                                                }
                                                let _e335 = phi_397_;
                                                if _e335 {
                                                    let _e338 = vec3<u32>(round((_e331 * vec3<f32>(31f, 63f, 31f))));
                                                    phi_418_ = (((_e338.x << bitcast<u32>(11u)) | (_e338.y << bitcast<u32>(5u))) | _e338.z);
                                                    break;
                                                }
                                                let _e351 = vec2<u32>(round((_e331.xy * 255f)));
                                                phi_418_ = (_e351.x | (_e351.y << bitcast<u32>(8u)));
                                                break;
                                            }
                                        }
                                        let _e358 = phi_418_;
                                        phi_419_ = _e358;
                                    }
                                    let _e360 = phi_419_;
                                    if (_e360 != 0u) {
                                        let _e363 = max((_e98.x / 128u), 1u);
                                        let _e364 = (_e360 - 1u);
                                        phi_453_ = _e282;
                                        if (_e102 != 6u) {
                                            phi_442_ = _e282;
                                            if (_e237 == 0u) {
                                                phi_442_ = vec2<f32>(clamp(_e282.x, 0.5f, (f32(_e280.x) - 0.5f)), _e282.y);
                                            }
                                            let _e380 = phi_442_;
                                            phi_452_ = _e380;
                                            if (_e247 == 0u) {
                                                phi_452_ = vec2<f32>(_e380.x, clamp(_e380.y, 0.5f, (f32(_e280.y) - 0.5f)));
                                            }
                                            let _e391 = phi_452_;
                                            phi_453_ = _e391;
                                        }
                                        let _e393 = phi_453_;
                                        phi_464_ = ((vec2<f32>(((vec2<u32>((_e364 % _e363), (_e364 / _e363)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e393) - vec2<f32>((_e284 * vec2<u32>(120u, 120u))));
                                        phi_465_ = true;
                                        break;
                                    }
                                }
                                local_4 = ((_e266 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                local_5 = (_e268 + (_e266.x * _e266.y));
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e460 = local_4;
                                phi_317_ = _e460;
                                let _e463 = local_5;
                                phi_320_ = _e463;
                                phi_322_ = (_e270 + 1u);
                            }
                        }
                        let _e409 = phi_464_;
                        let _e411 = phi_465_;
                        phi_467_ = _e409;
                        if _e411 {
                            break;
                        }
                        phi_467_ = vec2<f32>(4.5f, 4.5f);
                        break;
                    }
                }
                let _e413 = phi_467_;
                let _e416 = textureSampleLevel(base_image, material_sampler, (_e413 / vec2<f32>(_e98)), 0f);
                phi_472_ = _e416;
                break;
            }
        }
        let _e418 = phi_472_;
        let _e424 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp((_e88 * _e418.w), 0f, 1f) < _e424) {
            discard;
        }
    }
    let _e428 = (_e65 >> bitcast<u32>(1u));
    if (_e428 != 0u) {
        if ((fract((52.982f * fract(dot(floor(_e66.xy), vec2<f32>(0.06711f, 0.00584f))))) < (f32((_e428 & 255u)) * 0.003921569f)) == ((_e428 & 256u) != 0u)) {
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
