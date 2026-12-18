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
    var phi_145_: bool;
    var phi_165_: bool;
    var phi_174_: vec3<f32>;
    var phi_179_: bool;
    var phi_200_: u32;
    var local: bool;
    var phi_206_: bool;
    var local_1: bool;
    var phi_230_: bool;
    var phi_239_: vec3<f32>;
    var phi_244_: bool;
    var phi_265_: u32;
    var phi_290_: f32;
    var phi_302_: f32;
    var phi_312_: vec2<u32>;
    var phi_315_: u32;
    var phi_317_: u32;
    var phi_338_: bool;
    var local_2: bool;
    var phi_353_: bool;
    var local_3: bool;
    var phi_378_: bool;
    var phi_387_: vec3<f32>;
    var phi_392_: bool;
    var phi_413_: u32;
    var phi_414_: u32;
    var phi_437_: vec2<f32>;
    var phi_447_: vec2<f32>;
    var phi_448_: vec2<f32>;
    var phi_459_: vec2<f32>;
    var phi_460_: bool;
    var phi_462_: vec2<f32>;
    var phi_467_: vec4<f32>;
    var phi_470_: f32;
    var local_4: vec2<u32>;
    var local_5: u32;

    let _e56 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e57 = in_u002e_var_u002e_TEXCOORD1_1;
    let _e58 = global;
    let _e60 = dpdxCoarse(_e56);
    let _e61 = dpdyCoarse(_e56);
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
        let _e81 = material.flags[3i];
        phi_470_ = _e78;
        if ((_e81 & 16u) == 0u) {
            let _e86 = material.flags[2i];
            let _e88 = (_e86 >> bitcast<u32>(8u));
            switch bitcast<i32>(0u) {
                default: {
                    if ((_e88 & 31u) == 0u) {
                        let _e92 = textureSampleGrad(base_image, material_sampler, _e56, _e60, _e61);
                        phi_467_ = _e92;
                        break;
                    }
                    let _e93 = textureDimensions(base_image, 0i);
                    switch bitcast<i32>(0u) {
                        default: {
                            let _e97 = (_e88 & 7u);
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e99 = (_e97 >= 3u);
                                    phi_145_ = false;
                                    local = _e99;
                                    local_2 = _e99;
                                    if _e99 {
                                        phi_145_ = (_e97 <= 5u);
                                    }
                                    let _e102 = phi_145_;
                                    let _e109 = textureLoad(base_image, vec3<i32>(0i, bitcast<i32>((_e93.y - min(select(1u, 4u, _e102), _e93.y))), 0i).xy, 0i);
                                    let _e110 = (_e97 == 6u);
                                    local_1 = _e110;
                                    local_3 = _e110;
                                    if _e110 {
                                        phi_200_ = u32(clamp(_e109.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e115 = clamp(_e109.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_165_ = true;
                                    if (_e97 != 2u) {
                                        phi_165_ = (_e97 == 4u);
                                    }
                                    let _e119 = phi_165_;
                                    phi_174_ = _e115;
                                    if _e119 {
                                        phi_174_ = mix((_e115 * 12.92f), ((pow(_e115, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e115));
                                    }
                                    let _e127 = phi_174_;
                                    phi_179_ = true;
                                    if (_e97 != 3u) {
                                        phi_179_ = (_e97 == 4u);
                                    }
                                    let _e131 = phi_179_;
                                    if _e131 {
                                        let _e134 = vec3<u32>(round((_e127 * vec3<f32>(31f, 63f, 31f))));
                                        phi_200_ = (((_e134.x << bitcast<u32>(11u)) | (_e134.y << bitcast<u32>(5u))) | _e134.z);
                                        break;
                                    }
                                    let _e147 = vec2<u32>(round((_e127.xy * 255f)));
                                    phi_200_ = (_e147.x | (_e147.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e154 = phi_200_;
                            switch bitcast<i32>(0u) {
                                default: {
                                    let _e157 = local;
                                    phi_206_ = false;
                                    if _e157 {
                                        phi_206_ = (_e97 <= 5u);
                                    }
                                    let _e160 = phi_206_;
                                    let _e161 = select(1u, 4u, _e160);
                                    let _e172 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e161 % _e93.x)), bitcast<i32>((_e93.y - min((((_e161 / _e93.x) + 1u) * _e161), _e93.y))), 0i).xy, 0i);
                                    let _e174 = local_1;
                                    if _e174 {
                                        phi_265_ = u32(clamp(_e172.x, 0f, 65535f));
                                        break;
                                    }
                                    let _e179 = clamp(_e172.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                    phi_230_ = true;
                                    if (_e97 != 2u) {
                                        phi_230_ = (_e97 == 4u);
                                    }
                                    let _e183 = phi_230_;
                                    phi_239_ = _e179;
                                    if _e183 {
                                        phi_239_ = mix((_e179 * 12.92f), ((pow(_e179, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e179));
                                    }
                                    let _e191 = phi_239_;
                                    phi_244_ = true;
                                    if (_e97 != 3u) {
                                        phi_244_ = (_e97 == 4u);
                                    }
                                    let _e195 = phi_244_;
                                    if _e195 {
                                        let _e198 = vec3<u32>(round((_e191 * vec3<f32>(31f, 63f, 31f))));
                                        phi_265_ = (((_e198.x << bitcast<u32>(11u)) | (_e198.y << bitcast<u32>(5u))) | _e198.z);
                                        break;
                                    }
                                    let _e211 = vec2<u32>(round((_e191.xy * 255f)));
                                    phi_265_ = (_e211.x | (_e211.y << bitcast<u32>(8u)));
                                    break;
                                }
                            }
                            let _e218 = phi_265_;
                            let _e220 = max(vec2<u32>(_e154, _e218), vec2<u32>(1u, 1u));
                            let _e221 = vec2<f32>(_e220);
                            let _e222 = (_e60 * _e221);
                            let _e223 = (_e61 * _e221);
                            let _e232 = (_e88 & 8u);
                            if (_e232 != 0u) {
                                let _e235 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_290_ = fract(_e235);
                            } else {
                                let _e238 = in_u002e_var_u002e_TEXCOORD0_1[0i];
                                phi_290_ = clamp(_e238, 0f, 1f);
                            }
                            let _e241 = phi_290_;
                            let _e242 = (_e88 & 16u);
                            if (_e242 != 0u) {
                                let _e245 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_302_ = fract(_e245);
                            } else {
                                let _e248 = in_u002e_var_u002e_TEXCOORD0_1[1i];
                                phi_302_ = clamp(_e248, 0f, 1f);
                            }
                            let _e251 = phi_302_;
                            let _e252 = vec2<f32>(_e241, _e251);
                            phi_312_ = ((_e220 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                            phi_315_ = 2u;
                            phi_317_ = 0u;
                            loop {
                                let _e261 = phi_312_;
                                let _e263 = phi_315_;
                                let _e265 = phi_317_;
                                phi_459_ = vec2<f32>();
                                phi_460_ = false;
                                if (_e265 <= 10u) {
                                    let _e268 = all((_e261 == vec2<u32>(1u, 1u)));
                                    if select(true, _e268, (_e265 < u32(clamp((0.5f * log2(max(1f, max(dot(_e222, _e222), dot(_e223, _e223))))), 0f, 10f)))) {
                                        let _e272 = (vec2(_e265) & vec2<u32>(31u, 31u));
                                        let _e275 = max((_e220 >> bitcast<vec2<u32>>(_e272)), vec2<u32>(1u, 1u));
                                        let _e277 = (_e252 * vec2<f32>(_e275));
                                        let _e279 = ((min(vec2<u32>((_e252 * _e221)), (_e220 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e272));
                                        phi_338_ = false;
                                        if _e268 {
                                            phi_338_ = (_e97 != 6u);
                                        }
                                        let _e282 = phi_338_;
                                        if _e282 {
                                            phi_414_ = 1u;
                                        } else {
                                            switch bitcast<i32>(0u) {
                                                default: {
                                                    let _e291 = local_2;
                                                    phi_353_ = false;
                                                    if _e291 {
                                                        phi_353_ = (_e97 <= 5u);
                                                    }
                                                    let _e294 = phi_353_;
                                                    let _e295 = select(1u, 4u, _e294);
                                                    let _e296 = (((_e263 + (_e279.y * _e261.x)) + _e279.x) * _e295);
                                                    let _e307 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e296 % _e93.x)), bitcast<i32>((_e93.y - min((((_e296 / _e93.x) + 1u) * _e295), _e93.y))), 0i).xy, 0i);
                                                    let _e309 = local_3;
                                                    if _e309 {
                                                        phi_413_ = u32(clamp(_e307.x, 0f, 65535f));
                                                        break;
                                                    }
                                                    let _e314 = clamp(_e307.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                    phi_378_ = true;
                                                    if (_e97 != 2u) {
                                                        phi_378_ = (_e97 == 4u);
                                                    }
                                                    let _e318 = phi_378_;
                                                    phi_387_ = _e314;
                                                    if _e318 {
                                                        phi_387_ = mix((_e314 * 12.92f), ((pow(_e314, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e314));
                                                    }
                                                    let _e326 = phi_387_;
                                                    phi_392_ = true;
                                                    if (_e97 != 3u) {
                                                        phi_392_ = (_e97 == 4u);
                                                    }
                                                    let _e330 = phi_392_;
                                                    if _e330 {
                                                        let _e333 = vec3<u32>(round((_e326 * vec3<f32>(31f, 63f, 31f))));
                                                        phi_413_ = (((_e333.x << bitcast<u32>(11u)) | (_e333.y << bitcast<u32>(5u))) | _e333.z);
                                                        break;
                                                    }
                                                    let _e346 = vec2<u32>(round((_e326.xy * 255f)));
                                                    phi_413_ = (_e346.x | (_e346.y << bitcast<u32>(8u)));
                                                    break;
                                                }
                                            }
                                            let _e353 = phi_413_;
                                            phi_414_ = _e353;
                                        }
                                        let _e355 = phi_414_;
                                        if (_e355 != 0u) {
                                            let _e358 = max((_e93.x / 128u), 1u);
                                            let _e359 = (_e355 - 1u);
                                            phi_448_ = _e277;
                                            if (_e97 != 6u) {
                                                phi_437_ = _e277;
                                                if (_e232 == 0u) {
                                                    phi_437_ = vec2<f32>(clamp(_e277.x, 0.5f, (f32(_e275.x) - 0.5f)), _e277.y);
                                                }
                                                let _e375 = phi_437_;
                                                phi_447_ = _e375;
                                                if (_e242 == 0u) {
                                                    phi_447_ = vec2<f32>(_e375.x, clamp(_e375.y, 0.5f, (f32(_e275.y) - 0.5f)));
                                                }
                                                let _e386 = phi_447_;
                                                phi_448_ = _e386;
                                            }
                                            let _e388 = phi_448_;
                                            phi_459_ = ((vec2<f32>(((vec2<u32>((_e359 % _e358), (_e359 / _e358)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e388) - vec2<f32>((_e279 * vec2<u32>(120u, 120u))));
                                            phi_460_ = true;
                                            break;
                                        }
                                    }
                                    local_4 = ((_e261 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                    local_5 = (_e263 + (_e261.x * _e261.y));
                                    continue;
                                } else {
                                    break;
                                }
                                continuing {
                                    let _e441 = local_4;
                                    phi_312_ = _e441;
                                    let _e444 = local_5;
                                    phi_315_ = _e444;
                                    phi_317_ = (_e265 + 1u);
                                }
                            }
                            let _e404 = phi_459_;
                            let _e406 = phi_460_;
                            phi_462_ = _e404;
                            if _e406 {
                                break;
                            }
                            phi_462_ = vec2<f32>(4.5f, 4.5f);
                            break;
                        }
                    }
                    let _e408 = phi_462_;
                    let _e411 = textureSampleLevel(base_image, material_sampler, (_e408 / vec2<f32>(_e93)), 0f);
                    phi_467_ = _e411;
                    break;
                }
            }
            let _e413 = phi_467_;
            phi_470_ = (_e78 * _e413.w);
        }
        let _e417 = phi_470_;
        let _e421 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp(_e417, 0f, 1f) < _e421) {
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
