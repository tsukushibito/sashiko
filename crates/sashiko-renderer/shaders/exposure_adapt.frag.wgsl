struct type_u002e_ConstantBuffer_u002e_Adapt {
    elapsed: f32,
    reset: u32,
    locked: u32,
}

@group(0) @binding(0)
var meter: texture_2d<f32>;
@group(0) @binding(1)
var history: texture_2d<f32>;
@group(0) @binding(255) var<uniform> params: type_u002e_ConstantBuffer_u002e_Adapt;
var<private> out_u002e_var_u002e_SV_Target0_: vec4<f32>;

fn main_1() {
    var phi_49_: f32;
    var phi_60_: bool;
    var phi_61_: bool;
    var phi_76_: f32;
    var phi_77_: f32;

    let _e17 = textureLoad(meter, vec2<i32>(0i, 0i), 0i);
    let _e18 = textureLoad(history, vec2<i32>(0i, 0i), 0i);
    let _e20 = params.reset;
    if (_e20 == 2u) {
        phi_49_ = 0f;
    } else {
        phi_49_ = (_e18.x + _e18.y);
    }
    let _e26 = phi_49_;
    phi_61_ = false;
    if (_e17.y > 0f) {
        let _e30 = params.locked;
        phi_60_ = true;
        if (_e30 != 0u) {
            phi_60_ = (_e20 != 0u);
        }
        let _e34 = phi_60_;
        phi_61_ = _e34;
    }
    let _e36 = phi_61_;
    phi_77_ = _e26;
    if _e36 {
        if (_e20 != 0u) {
            phi_76_ = _e17.x;
        } else {
            let _e42 = params.elapsed;
            phi_76_ = (_e26 + clamp((_e17.x - _e26), (-3f * _e42), _e42));
        }
        let _e47 = phi_76_;
        phi_77_ = _e47;
    }
    let _e49 = phi_77_;
    let _e52 = (round((_e49 * 256f)) * 0.00390625f);
    out_u002e_var_u002e_SV_Target0_ = vec4<f32>(_e52, (_e49 - _e52), 0f, 1f);
    return;
}

@fragment
fn main() -> @location(0) vec4<f32> {
    main_1();
    let _e1 = out_u002e_var_u002e_SV_Target0_;
    return _e1;
}
