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
    var phi_57_: f32;
    var phi_84_: f32;
    var phi_109_: vec3<f32>;

    let _e21 = global;
    let _e23 = params.scale;
    let _e25 = params.automatic;
    if (_e25 != 0u) {
        let _e27 = textureLoad(adapted, vec2<i32>(0i, 0i), 0i);
        phi_57_ = exp2(_e27.y);
    } else {
        phi_57_ = 1f;
    }
    let _e31 = phi_57_;
    let _e34 = vec2<i32>(_e21.xy);
    let _e39 = textureLoad(scene, vec3<i32>(_e34.x, _e34.y, 0i).xy, 0i);
    let _e42 = max(vec3<f32>(0f, 0f, 0f), (_e39.xyz * (_e23 * _e31)));
    switch bitcast<i32>(0u) {
        default: {
            let _e48 = min(_e42.x, min(_e42.y, _e42.z));
            if (_e48 < 0.08f) {
                phi_84_ = (_e48 - ((6.25f * _e48) * _e48));
            } else {
                phi_84_ = 0.04f;
            }
            let _e54 = phi_84_;
            let _e56 = (_e42 - vec3(_e54));
            let _e61 = max(_e56.x, max(_e56.y, _e56.z));
            if (_e61 < 0.76f) {
                phi_109_ = _e56;
                break;
            }
            let _e65 = (1f - (0.057600003f / (_e61 + -0.52f)));
            phi_109_ = mix((_e56 * (_e65 / max(_e61, 0.00000000000000000001f))), vec3(_e65), vec3((1f - (1f / ((0.15f * (_e61 - _e65)) + 1f)))));
            break;
        }
    }
    let _e78 = phi_109_;
    let _e79 = clamp(_e78, vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e79.x, _e79.y, _e79.z, 1f);
    return;
}

@fragment
fn main(@builtin(position) param: vec4<f32>) -> @location(0) vec4<f32> {
    global = param;
    main_1();
    let _e3 = out_u002e_var_u002e_SV_Target0_;
    return _e3;
}
