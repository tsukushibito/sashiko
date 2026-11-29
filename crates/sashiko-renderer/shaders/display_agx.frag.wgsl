struct type_u002e_ConstantBuffer_u002e_Display {
    scale: f32,
    automatic: u32,
}

@group(0) @binding(0)
var scene: texture_2d<f32>;
@group(0) @binding(1)
var adapted: texture_2d<f32>;
@group(0) @binding(2)
var formation: texture_2d<f32>;
@group(0) @binding(255) var<uniform> params: type_u002e_ConstantBuffer_u002e_Display;
var<private> global: vec4<f32>;
var<private> out_u002e_var_u002e_SV_Target0_: vec4<f32>;

fn main_1() {
    var phi_80_: vec2<f32>;
    var phi_117_: bool;
    var phi_125_: vec3<i32>;
    var phi_131_: bool;
    var phi_138_: vec3<i32>;

    let _e45 = global;
    let _e47 = params.automatic;
    if (_e47 != 0u) {
        let _e49 = textureLoad(adapted, vec2<i32>(0i, 0i), 0i);
        phi_80_ = _e49.xy;
    } else {
        phi_80_ = vec2<f32>(0f, 0f);
    }
    let _e52 = phi_80_;
    let _e54 = params.scale;
    let _e61 = vec2<i32>(_e45.xy);
    let _e66 = textureLoad(scene, vec3<i32>(_e61.x, _e61.y, 0i).xy, 0i);
    let _e76 = (clamp(((log2(max((max(vec3<f32>(0f, 0f, 0f), (_e66.xyz * (_e54 * exp2((_e52.x + _e52.y))))) * mat3x3<f32>(vec3<f32>(0.559463f, 0.3047758f, 0.13581294f), vec3<f32>(0.07623326f, 0.7879524f, 0.13577485f), vec3<f32>(0.06553751f, 0.16454273f, 0.76974154f))), vec3<f32>(0.0000000001f, 0.0000000001f, 0.0000000001f))) + vec3<f32>(12.47393f, 12.47393f, 12.47393f)) * vec3<f32>(0.04f, 0.04f, 0.04f)), vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f)) * 56f);
    let _e78 = min(vec3<i32>(_e76), vec3<i32>(55i, 55i, 55i));
    let _e80 = (_e76 - vec3<f32>(_e78));
    phi_117_ = false;
    if (_e80.x >= _e80.y) {
        phi_117_ = (_e80.x >= _e80.z);
    }
    let _e87 = phi_117_;
    if _e87 {
        phi_125_ = vec3<i32>(1i, 0i, 0i);
    } else {
        phi_125_ = select(vec3<i32>(0i, 0i, 1i), vec3<i32>(0i, 1i, 0i), vec3((_e80.y >= _e80.z)));
    }
    let _e93 = phi_125_;
    phi_131_ = false;
    if (_e80.z <= _e80.y) {
        phi_131_ = (_e80.z <= _e80.x);
    }
    let _e98 = phi_131_;
    if _e98 {
        phi_138_ = vec3<i32>(0i, 0i, 1i);
    } else {
        phi_138_ = select(vec3<i32>(1i, 0i, 0i), vec3<i32>(0i, 1i, 0i), vec3((_e80.y <= _e80.x)));
    }
    let _e103 = phi_138_;
    let _e105 = max(_e80.x, max(_e80.y, _e80.z));
    let _e107 = min(_e80.x, min(_e80.y, _e80.z));
    let _e111 = ((((_e80.x + _e80.y) + _e80.z) - _e105) - _e107);
    let _e119 = textureLoad(formation, vec3<i32>((_e78.x + (57i * _e78.y)), _e78.z, 0i).xy, 0i);
    let _e123 = (_e78 + _e93);
    let _e131 = textureLoad(formation, vec3<i32>((_e123.x + (57i * _e123.y)), _e123.z, 0i).xy, 0i);
    let _e136 = (_e78 + vec3<i32>(1i, 1i, 1i));
    let _e137 = (_e136 - _e103);
    let _e145 = textureLoad(formation, vec3<i32>((_e137.x + (57i * _e137.y)), _e137.z, 0i).xy, 0i);
    let _e157 = textureLoad(formation, vec3<i32>((_e136.x + (57i * _e136.y)), _e136.z, 0i).xy, 0i);
    let _e163 = clamp(pow(max(((((_e119.xyz * (1f - _e105)) + (_e131.xyz * (_e105 - _e111))) + (_e145.xyz * (_e111 - _e107))) + (_e157.xyz * _e107)), vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.4f, 2.4f, 2.4f)), vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e163.x, _e163.y, _e163.z, 1f);
    return;
}

@fragment
fn main(@builtin(position) param: vec4<f32>) -> @location(0) vec4<f32> {
    global = param;
    main_1();
    let _e3 = out_u002e_var_u002e_SV_Target0_;
    return _e3;
}
