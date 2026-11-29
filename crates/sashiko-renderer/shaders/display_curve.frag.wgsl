struct type_u002e_ConstantBuffer_u002e_Display {
    scale: f32,
    automatic: u32,
}

@group(0) @binding(0)
var scene: texture_2d<f32>;
@group(0) @binding(1)
var adapted: texture_2d<f32>;
@group(0) @binding(255) var<uniform> params: type_u002e_ConstantBuffer_u002e_Display;
var<private> global: vec4<f32>;
var<private> out_u002e_var_u002e_SV_Target0_: vec4<f32>;

fn main_1() {
    var phi_55_: vec2<f32>;
    var phi_88_: f32;
    var phi_113_: vec3<f32>;

    let _e22 = global;
    let _e24 = params.automatic;
    if (_e24 != 0u) {
        let _e26 = textureLoad(adapted, vec2<i32>(0i, 0i), 0i);
        phi_55_ = _e26.xy;
    } else {
        phi_55_ = vec2<f32>(0f, 0f);
    }
    let _e29 = phi_55_;
    let _e31 = params.scale;
    let _e38 = vec2<i32>(_e22.xy);
    let _e43 = textureLoad(scene, vec3<i32>(_e38.x, _e38.y, 0i).xy, 0i);
    let _e46 = max(vec3<f32>(0f, 0f, 0f), (_e43.xyz * (_e31 * exp2((_e29.x + _e29.y)))));
    switch bitcast<i32>(0u) {
        default: {
            let _e52 = min(_e46.x, min(_e46.y, _e46.z));
            if (_e52 < 0.08f) {
                phi_88_ = (_e52 - ((6.25f * _e52) * _e52));
            } else {
                phi_88_ = 0.04f;
            }
            let _e58 = phi_88_;
            let _e60 = (_e46 - vec3(_e58));
            let _e65 = max(_e60.x, max(_e60.y, _e60.z));
            if (_e65 < 0.76f) {
                phi_113_ = _e60;
                break;
            }
            let _e69 = (1f - (0.057600003f / (_e65 + -0.52f)));
            phi_113_ = mix((_e60 * (_e69 / max(_e65, 0.00000000000000000001f))), vec3(_e69), vec3((1f - (1f / ((0.15f * (_e65 - _e69)) + 1f)))));
            break;
        }
    }
    let _e82 = phi_113_;
    let _e83 = clamp(_e82, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e83.x, _e83.y, _e83.z, 1f);
    return;
}

@fragment
fn main(@builtin(position) param: vec4<f32>) -> @location(0) vec4<f32> {
    global = param;
    main_1();
    let _e3 = out_u002e_var_u002e_SV_Target0_;
    return _e3;
}
