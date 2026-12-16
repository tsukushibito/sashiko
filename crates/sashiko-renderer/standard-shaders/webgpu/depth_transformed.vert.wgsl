struct type_u002e_ByteAddressBuffer {
    member: array<u32>,
}

struct type_u002e_ConstantBuffer_u002e_CameraData {
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    light_direction: vec4<f32>,
    light_color: vec4<f32>,
    environment: vec4<f32>,
    shadow_view_projection: array<mat4x4<f32>, 4>,
    shadow_splits: vec4<f32>,
    shadow_texel_world: vec4<f32>,
    shadow_depth_scale: vec4<f32>,
    camera_forward_blend: vec4<f32>,
    shadow_bias: vec4<f32>,
}

struct type_u002e_ConstantBuffer_u002e_Parameters {
    first_transform: u32,
}

struct VertexOutput {
    @location(0) member: vec2<f32>,
    @location(1) @interpolate(flat) member_1: u32,
    @builtin(position) member_2: vec4<f32>,
}

@group(0) @binding(4)
var<storage> transform_table: type_u002e_ByteAddressBuffer;
@group(0) @binding(0)
var<uniform> camera: type_u002e_ConstantBuffer_u002e_CameraData;
@group(0) @binding(255) var<uniform> parameters: type_u002e_ConstantBuffer_u002e_Parameters;
var<private> in_u002e_var_u002e_TEXCOORD0_1: vec3<f32>;
var<private> in_u002e_var_u002e_TEXCOORD3_1: vec2<f32>;
var<private> global: u32;
var<private> out_u002e_var_u002e_TEXCOORD0_: vec2<f32>;
var<private> out_u002e_var_u002e_TEXCOORD1_: u32;
var<private> global_1: vec4<f32> = vec4<f32>(0f, 0f, 0f, 1f);

fn main_1() {
    var phi_121_: vec2<f32>;
    var phi_122_: vec2<f32>;
    var phi_123_: vec2<f32>;
    var phi_124_: vec3<f32>;

    let _e27 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e28 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e29 = global;
    let _e31 = parameters.first_transform;
    let _e32 = min(_e31, 1023u);
    let _e36 = ((_e32 + min(_e29, (1023u - _e32))) * 96u);
    let _e42 = transform_table.member[((_e36 + 92u) >> bitcast<u32>(2u))];
    let _e43 = bitcast<f32>(_e42);
    if (_e43 >= 1f) {
        let _e52 = vec3<f32>(_e27.x, mix(_e27.y, _e28.x, (_e43 - 1f)), _e27.z);
        phi_123_ = (_e52.xz * _e28.y);
        phi_124_ = _e52;
    } else {
        phi_122_ = _e28;
        if (_e43 < 0f) {
            let _e59 = u32(min(-(_e43), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e59 == 0u) {
                        phi_121_ = _e28;
                        break;
                    }
                    phi_121_ = ((_e28 + vec2<f32>(f32((_e59 & 15u)), f32(((_e59 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e59 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e77 = phi_121_;
            phi_122_ = _e77;
        }
        let _e79 = phi_122_;
        phi_123_ = _e79;
        phi_124_ = _e27;
    }
    let _e81 = phi_123_;
    let _e83 = phi_124_;
    let _e85 = (_e36 >> bitcast<u32>(2u));
    let _e88 = transform_table.member[_e85];
    let _e92 = transform_table.member[(_e85 + 1u)];
    let _e96 = transform_table.member[(_e85 + 2u)];
    let _e100 = transform_table.member[(_e85 + 3u)];
    let _e102 = bitcast<vec4<f32>>(vec4<u32>(_e88, _e92, _e96, _e100));
    let _e105 = ((_e36 + 16u) >> bitcast<u32>(2u));
    let _e108 = transform_table.member[_e105];
    let _e112 = transform_table.member[(_e105 + 1u)];
    let _e116 = transform_table.member[(_e105 + 2u)];
    let _e120 = transform_table.member[(_e105 + 3u)];
    let _e122 = bitcast<vec4<f32>>(vec4<u32>(_e108, _e112, _e116, _e120));
    let _e125 = ((_e36 + 32u) >> bitcast<u32>(2u));
    let _e128 = transform_table.member[_e125];
    let _e132 = transform_table.member[(_e125 + 1u)];
    let _e136 = transform_table.member[(_e125 + 2u)];
    let _e140 = transform_table.member[(_e125 + 3u)];
    let _e142 = bitcast<vec4<f32>>(vec4<u32>(_e128, _e132, _e136, _e140));
    let _e167 = ((((vec3<f32>(_e102.x, _e122.x, _e142.x) * _e83.x) + (vec3<f32>(_e102.y, _e122.y, _e142.y) * _e83.y)) + (vec3<f32>(_e102.z, _e122.z, _e142.z) * _e83.z)) + vec3<f32>(_e102.w, _e122.w, _e142.w));
    let _e169 = camera.view_projection;
    let _e188 = transform_table.member[((_e36 + 60u) >> bitcast<u32>(2u))];
    let _e197 = transform_table.member[((_e36 + 76u) >> bitcast<u32>(2u))];
    out_u002e_var_u002e_TEXCOORD0_ = _e81;
    out_u002e_var_u002e_TEXCOORD1_ = (select(0u, 1u, (bitcast<f32>(_e188) < 0f)) | (u32(bitcast<f32>(_e197)) << bitcast<u32>(1u)));
    global_1 = ((((_e169[0] * _e167.x) + (_e169[1] * _e167.y)) + (_e169[2] * _e167.z)) + _e169[3]);
    return;
}

@vertex
fn main(@location(0) in_u002e_var_u002e_TEXCOORD0_: vec3<f32>, @location(3) in_u002e_var_u002e_TEXCOORD3_: vec2<f32>, @builtin(instance_index) param: u32) -> VertexOutput {
    in_u002e_var_u002e_TEXCOORD0_1 = in_u002e_var_u002e_TEXCOORD0_;
    in_u002e_var_u002e_TEXCOORD3_1 = in_u002e_var_u002e_TEXCOORD3_;
    global = param;
    main_1();
    let _e10 = global_1.y;
    global_1.y = -(_e10);
    let _e12 = out_u002e_var_u002e_TEXCOORD0_;
    let _e13 = out_u002e_var_u002e_TEXCOORD1_;
    let _e14 = global_1;
    return VertexOutput(_e12, _e13, _e14);
}
