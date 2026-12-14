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
var<private> global: bool;

fn main_1() {
    var phi_105_: bool;
    var phi_106_: bool;
    var phi_139_: bool;
    var phi_159_: bool;
    var phi_168_: vec3<f32>;
    var phi_173_: bool;
    var phi_194_: u32;
    var local: bool;
    var phi_200_: bool;
    var local_1: bool;
    var phi_224_: bool;
    var phi_233_: vec3<f32>;
    var phi_238_: bool;
    var phi_259_: u32;
    var phi_284_: f32;
    var phi_296_: f32;
    var phi_301_: vec2<u32>;
    var phi_304_: u32;
    var phi_306_: u32;
    var local_2: bool;
    var phi_341_: bool;
    var local_3: bool;
    var phi_366_: bool;
    var phi_375_: vec3<f32>;
    var phi_380_: bool;
    var phi_401_: u32;
    var phi_402_: u32;
    var phi_425_: vec2<f32>;
    var phi_435_: vec2<f32>;
    var phi_436_: vec2<f32>;
    var phi_447_: vec2<f32>;
    var phi_448_: bool;
    var phi_450_: vec2<f32>;
    var phi_455_: vec4<f32>;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e56 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e57 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e58 = global;
    let _e60 = dpdx(_e56);
    let _e61 = dpdy(_e56);
    let _e64 = material.flags[0i];
    phi_106_ = true;
    if (_e64 != 2u) {
        phi_105_ = false;
        if (_e58 == (_e57 != 0u)) {
            let _e69 = material.flags[1i];
            phi_105_ = (_e69 == 0u);
        }
        let _e72 = phi_105_;
        phi_106_ = _e72;
    }
    let _e74 = phi_106_;
    if _e74 {
        discard;
    }
    if (_e64 == 1u) {
        let _e78 = material.base_factor[3i];
        let _e81 = material.flags[2i];
        let _e83 = (_e81 >> bitcast<u32>(8u));
        switch bitcast<i32>(0u) {
            default: {
                if ((_e83 & 31u) == 0u) {
                    let _e87 = textureSampleGrad(base_image, material_sampler, _e56, _e60, _e61);
                    phi_455_ = _e87;
                    break;
                }
                let _e88 = textureDimensions(base_image, 0i);
                switch bitcast<i32>(0u) {
                    default: {
                        let _e92 = (_e83 & 7u);
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e94 = (_e92 >= 3u);
                                phi_139_ = false;
                                local = _e94;
                                local_2 = _e94;
                                if _e94 {
                                    phi_139_ = (_e92 <= 5u);
                                }
                                let _e97 = phi_139_;
                                let _e104 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e88.y - min(select(1u, 4u, _e97), _e88.y))), 0i).xy, 0i);
                                let _e105 = (_e92 == 6u);
                                local_1 = _e105;
                                local_3 = _e105;
                                if _e105 {
                                    phi_194_ = u32(clamp(_e104.x, 0f, 65535f));
                                    break;
                                }
                                let _e110 = clamp(_e104.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_159_ = true;
                                if (_e92 != 2u) {
                                    phi_159_ = (_e92 == 4u);
                                }
                                let _e114 = phi_159_;
                                phi_168_ = _e110;
                                if _e114 {
                                    phi_168_ = mix((_e110 * 12.92f), ((pow(_e110, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e110));
                                }
                                let _e122 = phi_168_;
                                phi_173_ = true;
                                if (_e92 != 3u) {
                                    phi_173_ = (_e92 == 4u);
                                }
                                let _e126 = phi_173_;
                                if _e126 {
                                    let _e129 = vec3<u32>(round((_e122 * vec3<f32>(31f, 63f, 31f))));
                                    phi_194_ = (((_e129.x << bitcast<u32>(11u)) | (_e129.y << bitcast<u32>(5u))) | _e129.z);
                                    break;
                                }
                                let _e142 = vec2<u32>(round((_e122.xy * 255f)));
                                phi_194_ = (_e142.x | (_e142.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e149 = phi_194_;
                        switch bitcast<i32>(0u) {
                            default: {
                                let _e152 = local;
                                phi_200_ = false;
                                if _e152 {
                                    phi_200_ = (_e92 <= 5u);
                                }
                                let _e155 = phi_200_;
                                let _e156 = select(1u, 4u, _e155);
                                let _e167 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e156 % _e88.x)), bitcast<i32>((_e88.y - min((((_e156 / _e88.x) + 1u) * _e156), _e88.y))), 0i).xy, 0i);
                                let _e169 = local_1;
                                if _e169 {
                                    phi_259_ = u32(clamp(_e167.x, 0f, 65535f));
                                    break;
                                }
                                let _e174 = clamp(_e167.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                phi_224_ = true;
                                if (_e92 != 2u) {
                                    phi_224_ = (_e92 == 4u);
                                }
                                let _e178 = phi_224_;
                                phi_233_ = _e174;
                                if _e178 {
                                    phi_233_ = mix((_e174 * 12.92f), ((pow(_e174, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e174));
                                }
                                let _e186 = phi_233_;
                                phi_238_ = true;
                                if (_e92 != 3u) {
                                    phi_238_ = (_e92 == 4u);
                                }
                                let _e190 = phi_238_;
                                if _e190 {
                                    let _e193 = vec3<u32>(round((_e186 * vec3<f32>(31f, 63f, 31f))));
                                    phi_259_ = (((_e193.x << bitcast<u32>(11u)) | (_e193.y << bitcast<u32>(5u))) | _e193.z);
                                    break;
                                }
                                let _e206 = vec2<u32>(round((_e186.xy * 255f)));
                                phi_259_ = (_e206.x | (_e206.y << bitcast<u32>(8u)));
                                break;
                            }
                        }
                        let _e213 = phi_259_;
                        let _e215 = max(vec2<u32>(_e149, _e213), vec2<u32>(1u, 1u));
                        let _e216 = vec2<f32>(_e215);
                        let _e217 = (_e60 * _e216);
                        let _e218 = (_e61 * _e216);
                        let _e227 = (_e83 & 8u);
                        if (_e227 != 0u) {
                            let _e230 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_284_ = fract(_e230);
                        } else {
                            let _e233 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                            phi_284_ = clamp(_e233, 0f, 1f);
                        }
                        let _e236 = phi_284_;
                        let _e237 = (_e83 & 16u);
                        if (_e237 != 0u) {
                            let _e240 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_296_ = fract(_e240);
                        } else {
                            let _e243 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                            phi_296_ = clamp(_e243, 0f, 1f);
                        }
                        let _e246 = phi_296_;
                        phi_301_ = ((_e215 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                        phi_304_ = 2u;
                        phi_306_ = 0u;
                        loop {
                            let _e251 = phi_301_;
                            let _e253 = phi_304_;
                            let _e255 = phi_306_;
                            phi_447_ = vec2<f32>();
                            phi_448_ = false;
                            if (_e255 <= 10u) {
                                let _e258 = all((_e251 == vec2<u32>(1u, 1u)));
                                if select(true, _e258, (_e255 < u32(clamp((0.5f * log2(max(1f, max(dot(_e217, _e217), dot(_e218, _e218))))), 0f, 10f)))) {
                                    let _e265 = max((_e215 >> bitcast<vec2<u32>>((vec2(_e255) & vec2<u32>(31u, 31u)))), vec2<u32>(1u, 1u));
                                    let _e267 = (vec2<f32>(_e236, _e246) * vec2<f32>(_e265));
                                    let _e271 = (min(vec2<u32>(_e267), (_e265 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u));
                                    if _e258 {
                                        phi_402_ = 1u;
                                    } else {
                                        switch bitcast<i32>(0u) {
                                            default: {
                                                let _e280 = local_2;
                                                phi_341_ = false;
                                                if _e280 {
                                                    phi_341_ = (_e92 <= 5u);
                                                }
                                                let _e283 = phi_341_;
                                                let _e284 = select(1u, 4u, _e283);
                                                let _e285 = (((_e253 + (_e271.y * _e251.x)) + _e271.x) * _e284);
                                                let _e296 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e285 % _e88.x)), bitcast<i32>((_e88.y - min((((_e285 / _e88.x) + 1u) * _e284), _e88.y))), 0i).xy, 0i);
                                                let _e298 = local_3;
                                                if _e298 {
                                                    phi_401_ = u32(clamp(_e296.x, 0f, 65535f));
                                                    break;
                                                }
                                                let _e303 = clamp(_e296.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                phi_366_ = true;
                                                if (_e92 != 2u) {
                                                    phi_366_ = (_e92 == 4u);
                                                }
                                                let _e307 = phi_366_;
                                                phi_375_ = _e303;
                                                if _e307 {
                                                    phi_375_ = mix((_e303 * 12.92f), ((pow(_e303, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e303));
                                                }
                                                let _e315 = phi_375_;
                                                phi_380_ = true;
                                                if (_e92 != 3u) {
                                                    phi_380_ = (_e92 == 4u);
                                                }
                                                let _e319 = phi_380_;
                                                if _e319 {
                                                    let _e322 = vec3<u32>(round((_e315 * vec3<f32>(31f, 63f, 31f))));
                                                    phi_401_ = (((_e322.x << bitcast<u32>(11u)) | (_e322.y << bitcast<u32>(5u))) | _e322.z);
                                                    break;
                                                }
                                                let _e335 = vec2<u32>(round((_e315.xy * 255f)));
                                                phi_401_ = (_e335.x | (_e335.y << bitcast<u32>(8u)));
                                                break;
                                            }
                                        }
                                        let _e342 = phi_401_;
                                        phi_402_ = _e342;
                                    }
                                    let _e344 = phi_402_;
                                    if (_e344 != 0u) {
                                        let _e347 = max((_e88.x / 128u), 1u);
                                        let _e348 = (_e344 - 1u);
                                        phi_436_ = _e267;
                                        if (_e92 != 6u) {
                                            phi_425_ = _e267;
                                            if (_e227 == 0u) {
                                                phi_425_ = vec2<f32>(clamp(_e267.x, 0.5f, (f32(_e265.x) - 0.5f)), _e267.y);
                                            }
                                            let _e364 = phi_425_;
                                            phi_435_ = _e364;
                                            if (_e237 == 0u) {
                                                phi_435_ = vec2<f32>(_e364.x, clamp(_e364.y, 0.5f, (f32(_e265.y) - 0.5f)));
                                            }
                                            let _e375 = phi_435_;
                                            phi_436_ = _e375;
                                        }
                                        let _e377 = phi_436_;
                                        phi_447_ = ((vec2<f32>(((vec2<u32>((_e348 % _e347), (_e348 / _e347)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e377) - vec2<f32>((_e271 * vec2<u32>(120u, 120u))));
                                        phi_448_ = true;
                                        break;
                                    }
                                }
                                local_4 = ((_e251 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                local_5 = (_e253 + (_e251.x * _e251.y));
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e428 = local_4;
                                phi_301_ = _e428;
                                let _e431 = local_5;
                                phi_304_ = _e431;
                                phi_306_ = (_e255 + 1u);
                            }
                        }
                        let _e393 = phi_447_;
                        let _e395 = phi_448_;
                        phi_450_ = _e393;
                        if _e395 {
                            break;
                        }
                        phi_450_ = vec2<f32>(4.5f, 4.5f);
                        break;
                    }
                }
                let _e397 = phi_450_;
                let _e400 = textureSampleLevel(base_image, material_sampler, (_e397 / vec2<f32>(_e88)), 0f);
                phi_455_ = _e400;
                break;
            }
        }
        let _e402 = phi_455_;
        let _e408 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp((_e78 * _e402.w), 0f, 1f) < _e408) {
            discard;
        }
    }
    return;
}

@fragment
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec2<f32>, @location(1) @interpolate(flat) in_u002e_var_u002e_TEXCOORD1_: u32, @builtin(front_facing) param: bool) {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    in_u002e_var_u002e_TEXCOORD1_1 = in_u002e_var_u002e_TEXCOORD1_;
    global = param;
    main_1();
}
