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
    var phi_306_: vec2<u32>;
    var phi_309_: u32;
    var phi_311_: u32;
    var phi_332_: bool;
    var local_2: bool;
    var phi_347_: bool;
    var local_3: bool;
    var phi_372_: bool;
    var phi_381_: vec3<f32>;
    var phi_386_: bool;
    var phi_407_: u32;
    var phi_408_: u32;
    var phi_431_: vec2<f32>;
    var phi_441_: vec2<f32>;
    var phi_442_: vec2<f32>;
    var phi_453_: vec2<f32>;
    var phi_454_: bool;
    var phi_456_: vec2<f32>;
    var phi_461_: vec4<f32>;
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
                    phi_461_ = _e87;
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
                        let _e247 = vec2<f32>(_e236, _e246);
                        phi_306_ = ((_e215 + vec2<u32>(119u, 119u)) / vec2<u32>(120u, 120u));
                        phi_309_ = 2u;
                        phi_311_ = 0u;
                        loop {
                            let _e256 = phi_306_;
                            let _e258 = phi_309_;
                            let _e260 = phi_311_;
                            phi_453_ = vec2<f32>();
                            phi_454_ = false;
                            if (_e260 <= 10u) {
                                let _e263 = all((_e256 == vec2<u32>(1u, 1u)));
                                if select(true, _e263, (_e260 < u32(clamp((0.5f * log2(max(1f, max(dot(_e217, _e217), dot(_e218, _e218))))), 0f, 10f)))) {
                                    let _e267 = (vec2(_e260) & vec2<u32>(31u, 31u));
                                    let _e270 = max((_e215 >> bitcast<vec2<u32>>(_e267)), vec2<u32>(1u, 1u));
                                    let _e272 = (_e247 * vec2<f32>(_e270));
                                    let _e274 = ((min(vec2<u32>((_e247 * _e216)), (_e215 - vec2<u32>(1u, 1u))) / vec2<u32>(120u, 120u)) >> bitcast<vec2<u32>>(_e267));
                                    phi_332_ = false;
                                    if _e263 {
                                        phi_332_ = (_e92 != 6u);
                                    }
                                    let _e277 = phi_332_;
                                    if _e277 {
                                        phi_408_ = 1u;
                                    } else {
                                        switch bitcast<i32>(0u) {
                                            default: {
                                                let _e286 = local_2;
                                                phi_347_ = false;
                                                if _e286 {
                                                    phi_347_ = (_e92 <= 5u);
                                                }
                                                let _e289 = phi_347_;
                                                let _e290 = select(1u, 4u, _e289);
                                                let _e291 = (((_e258 + (_e274.y * _e256.x)) + _e274.x) * _e290);
                                                let _e302 = textureLoad(base_image, vec3<i32>(bitcast<i32>((_e291 % _e88.x)), bitcast<i32>((_e88.y - min((((_e291 / _e88.x) + 1u) * _e290), _e88.y))), 0i).xy, 0i);
                                                let _e304 = local_3;
                                                if _e304 {
                                                    phi_407_ = u32(clamp(_e302.x, 0f, 65535f));
                                                    break;
                                                }
                                                let _e309 = clamp(_e302.xyz, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
                                                phi_372_ = true;
                                                if (_e92 != 2u) {
                                                    phi_372_ = (_e92 == 4u);
                                                }
                                                let _e313 = phi_372_;
                                                phi_381_ = _e309;
                                                if _e313 {
                                                    phi_381_ = mix((_e309 * 12.92f), ((pow(_e309, vec3<f32>(0.41666666f, 0.41666666f, 0.41666666f)) * 1.055f) - vec3<f32>(0.055f, 0.055f, 0.055f)), step(vec3<f32>(0.0031308f, 0.0031308f, 0.0031308f), _e309));
                                                }
                                                let _e321 = phi_381_;
                                                phi_386_ = true;
                                                if (_e92 != 3u) {
                                                    phi_386_ = (_e92 == 4u);
                                                }
                                                let _e325 = phi_386_;
                                                if _e325 {
                                                    let _e328 = vec3<u32>(round((_e321 * vec3<f32>(31f, 63f, 31f))));
                                                    phi_407_ = (((_e328.x << bitcast<u32>(11u)) | (_e328.y << bitcast<u32>(5u))) | _e328.z);
                                                    break;
                                                }
                                                let _e341 = vec2<u32>(round((_e321.xy * 255f)));
                                                phi_407_ = (_e341.x | (_e341.y << bitcast<u32>(8u)));
                                                break;
                                            }
                                        }
                                        let _e348 = phi_407_;
                                        phi_408_ = _e348;
                                    }
                                    let _e350 = phi_408_;
                                    if (_e350 != 0u) {
                                        let _e353 = max((_e88.x / 128u), 1u);
                                        let _e354 = (_e350 - 1u);
                                        phi_442_ = _e272;
                                        if (_e92 != 6u) {
                                            phi_431_ = _e272;
                                            if (_e227 == 0u) {
                                                phi_431_ = vec2<f32>(clamp(_e272.x, 0.5f, (f32(_e270.x) - 0.5f)), _e272.y);
                                            }
                                            let _e370 = phi_431_;
                                            phi_441_ = _e370;
                                            if (_e237 == 0u) {
                                                phi_441_ = vec2<f32>(_e370.x, clamp(_e370.y, 0.5f, (f32(_e270.y) - 0.5f)));
                                            }
                                            let _e381 = phi_441_;
                                            phi_442_ = _e381;
                                        }
                                        let _e383 = phi_442_;
                                        phi_453_ = ((vec2<f32>(((vec2<u32>((_e354 % _e353), (_e354 / _e353)) * vec2<u32>(128u, 128u)) + vec2<u32>(4u, 4u))) + _e383) - vec2<f32>((_e274 * vec2<u32>(120u, 120u))));
                                        phi_454_ = true;
                                        break;
                                    }
                                }
                                local_4 = ((_e256 + vec2<u32>(1u, 1u)) >> bitcast<vec2<u32>>(vec2<u32>(1u, 1u)));
                                local_5 = (_e258 + (_e256.x * _e256.y));
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e434 = local_4;
                                phi_306_ = _e434;
                                let _e437 = local_5;
                                phi_309_ = _e437;
                                phi_311_ = (_e260 + 1u);
                            }
                        }
                        let _e399 = phi_453_;
                        let _e401 = phi_454_;
                        phi_456_ = _e399;
                        if _e401 {
                            break;
                        }
                        phi_456_ = vec2<f32>(4.5f, 4.5f);
                        break;
                    }
                }
                let _e403 = phi_456_;
                let _e406 = textureSampleLevel(base_image, material_sampler, (_e403 / vec2<f32>(_e88)), 0f);
                phi_461_ = _e406;
                break;
            }
        }
        let _e408 = phi_461_;
        let _e414 = material.metallic_roughness_occlusion_cutoff[3i];
        if (clamp((_e78 * _e408.w), 0f, 1f) < _e414) {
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
