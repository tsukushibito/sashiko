struct type_u002e_ConstantBuffer_u002e_Adapt {
    elapsed: f32,
    reset: u32,
    locked: u32,
    compensation: f32,
}

@group(0) @binding(0)
var meter: texture_2d<f32>;
@group(0) @binding(1)
var history: texture_2d<f32>;
@group(0) @binding(255) var<uniform> params: type_u002e_ConstantBuffer_u002e_Adapt;
var<private> out_u002e_var_u002e_SV_Target0_: vec4<f32>;

fn main_1() {
    var phi_50_: f32;
    var phi_61_: bool;
    var phi_62_: bool;
    var phi_77_: f32;
    var phi_78_: f32;

    let _e18 = textureLoad(meter, vec2<i32>(0i, 0i), 0i);
    let _e19 = textureLoad(history, vec2<i32>(0i, 0i), 0i);
    let _e21 = params.reset;
    if (_e21 == 2u) {
        phi_50_ = 0f;
    } else {
        phi_50_ = (_e19.x + _e19.z);
    }
    let _e27 = phi_50_;
    phi_62_ = false;
    if (_e18.y > 0f) {
        let _e31 = params.locked;
        phi_61_ = true;
        if (_e31 != 0u) {
            phi_61_ = (_e21 != 0u);
        }
        let _e35 = phi_61_;
        phi_62_ = _e35;
    }
    let _e37 = phi_62_;
    phi_78_ = _e27;
    if _e37 {
        if (_e21 != 0u) {
            phi_77_ = _e18.x;
        } else {
            let _e43 = params.elapsed;
            phi_77_ = (_e27 + clamp((_e18.x - _e27), (-3f * _e43), _e43));
        }
        let _e48 = phi_77_;
        phi_78_ = _e48;
    }
    let _e50 = phi_78_;
    let _e53 = (round((_e50 * 256f)) * 0.00390625f);
    let _e55 = params.compensation;
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e53, (_e50 + _e55), (_e50 - _e53), 1f);
    return;
}

@fragment
fn main() -> @location(0) vec4<f32> {
    main_1();
    let _e1 = out_u002e_var_u002e_SV_Target0_;
    return _e1;
}
