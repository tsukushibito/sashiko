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
    var phi_82_: f32;
    var phi_113_: bool;
    var phi_121_: vec3<i32>;
    var phi_127_: bool;
    var phi_134_: vec3<i32>;

    let _e44 = global;
    let _e46 = params.scale;
    let _e48 = params.automatic;
    if (_e48 != 0u) {
        let _e50 = textureLoad(adapted, vec2<i32>(0i, 0i), 0i);
        phi_82_ = exp2(_e50.y);
    } else {
        phi_82_ = 1f;
    }
    let _e54 = phi_82_;
    let _e57 = vec2<i32>(_e44.xy);
    let _e62 = textureLoad(scene, vec3<i32>(_e57.x, _e57.y, 0i).xy, 0i);
    let _e72 = (clamp(((log2(max((max(vec3<f32>(0f, 0f, 0f), (_e62.xyz * (_e46 * _e54))) * mat3x3<f32>(vec3<f32>(0.559463f, 0.3047758f, 0.13581294f), vec3<f32>(0.07623326f, 0.7879524f, 0.13577485f), vec3<f32>(0.06553751f, 0.16454273f, 0.76974154f))), vec3<f32>(0.0000000001f, 0.0000000001f, 0.0000000001f))) + vec3<f32>(12.47393f, 12.47393f, 12.47393f)) * vec3<f32>(0.04f, 0.04f, 0.04f)), vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f)) * 56f);
    let _e74 = min(vec3<i32>(_e72), vec3<i32>(55i, 55i, 55i));
    let _e76 = (_e72 - vec3<f32>(_e74));
    phi_113_ = false;
    if (_e76.x >= _e76.y) {
        phi_113_ = (_e76.x >= _e76.z);
    }
    let _e83 = phi_113_;
    if _e83 {
        phi_121_ = vec3<i32>(1i, 0i, 0i);
    } else {
        phi_121_ = select(vec3<i32>(0i, 0i, 1i), vec3<i32>(0i, 1i, 0i), vec3((_e76.y >= _e76.z)));
    }
    let _e89 = phi_121_;
    phi_127_ = false;
    if (_e76.z <= _e76.y) {
        phi_127_ = (_e76.z <= _e76.x);
    }
    let _e94 = phi_127_;
    if _e94 {
        phi_134_ = vec3<i32>(0i, 0i, 1i);
    } else {
        phi_134_ = select(vec3<i32>(1i, 0i, 0i), vec3<i32>(0i, 1i, 0i), vec3((_e76.y <= _e76.x)));
    }
    let _e99 = phi_134_;
    let _e101 = max(_e76.x, max(_e76.y, _e76.z));
    let _e103 = min(_e76.x, min(_e76.y, _e76.z));
    let _e107 = ((((_e76.x + _e76.y) + _e76.z) - _e101) - _e103);
    let _e115 = textureLoad(formation, vec3<i32>((_e74.x + (57i * _e74.y)), _e74.z, 0i).xy, 0i);
    let _e119 = (_e74 + _e89);
    let _e127 = textureLoad(formation, vec3<i32>((_e119.x + (57i * _e119.y)), _e119.z, 0i).xy, 0i);
    let _e132 = (_e74 + vec3<i32>(1i, 1i, 1i));
    let _e133 = (_e132 - _e99);
    let _e141 = textureLoad(formation, vec3<i32>((_e133.x + (57i * _e133.y)), _e133.z, 0i).xy, 0i);
    let _e153 = textureLoad(formation, vec3<i32>((_e132.x + (57i * _e132.y)), _e132.z, 0i).xy, 0i);
    let _e159 = clamp(pow(max(((((_e115.xyz * (1f - _e101)) + (_e127.xyz * (_e101 - _e107))) + (_e141.xyz * (_e107 - _e103))) + (_e153.xyz * _e103)), vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.4f, 2.4f, 2.4f)), vec3<f32>(0f, 0f, 0f), vec3<f32>(1f, 1f, 1f));
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e159.x, _e159.y, _e159.z, 1f);
    return;
}

@fragment
fn main(@builtin(position) param: vec4<f32>) -> @location(0) vec4<f32> {
    global = param;
    main_1();
    let _e3 = out_u002e_var_u002e_SV_Target0_;
    return _e3;
}
