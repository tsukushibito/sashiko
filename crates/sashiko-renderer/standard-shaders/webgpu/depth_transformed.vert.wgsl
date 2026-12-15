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
    var phi_94_: vec2<f32>;
    var phi_95_: vec3<f32>;

    let _e24 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e25 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e26 = global;
    let _e28 = parameters.first_transform;
    let _e29 = min(_e28, 1023u);
    let _e33 = ((_e29 + min(_e26, (1023u - _e29))) * 96u);
    let _e39 = transform_table.member[((_e33 + 92u) >> bitcast<u32>(2u))];
    let _e40 = bitcast<f32>(_e39);
    phi_94_ = _e25;
    phi_95_ = _e24;
    if (_e40 >= 1f) {
        let _e49 = vec3<f32>(_e24.x, mix(_e24.y, _e25.x, (_e40 - 1f)), _e24.z);
        phi_94_ = (_e49.xz * _e25.y);
        phi_95_ = _e49;
    }
    let _e54 = phi_94_;
    let _e56 = phi_95_;
    let _e58 = (_e33 >> bitcast<u32>(2u));
    let _e61 = transform_table.member[_e58];
    let _e65 = transform_table.member[(_e58 + 1u)];
    let _e69 = transform_table.member[(_e58 + 2u)];
    let _e73 = transform_table.member[(_e58 + 3u)];
    let _e75 = bitcast<vec4<f32>>(vec4<u32>(_e61, _e65, _e69, _e73));
    let _e78 = ((_e33 + 16u) >> bitcast<u32>(2u));
    let _e81 = transform_table.member[_e78];
    let _e85 = transform_table.member[(_e78 + 1u)];
    let _e89 = transform_table.member[(_e78 + 2u)];
    let _e93 = transform_table.member[(_e78 + 3u)];
    let _e95 = bitcast<vec4<f32>>(vec4<u32>(_e81, _e85, _e89, _e93));
    let _e98 = ((_e33 + 32u) >> bitcast<u32>(2u));
    let _e101 = transform_table.member[_e98];
    let _e105 = transform_table.member[(_e98 + 1u)];
    let _e109 = transform_table.member[(_e98 + 2u)];
    let _e113 = transform_table.member[(_e98 + 3u)];
    let _e115 = bitcast<vec4<f32>>(vec4<u32>(_e101, _e105, _e109, _e113));
    let _e140 = ((((vec3<f32>(_e75.x, _e95.x, _e115.x) * _e56.x) + (vec3<f32>(_e75.y, _e95.y, _e115.y) * _e56.y)) + (vec3<f32>(_e75.z, _e95.z, _e115.z) * _e56.z)) + vec3<f32>(_e75.w, _e95.w, _e115.w));
    let _e142 = camera.view_projection;
    let _e161 = transform_table.member[((_e33 + 60u) >> bitcast<u32>(2u))];
    let _e170 = transform_table.member[((_e33 + 76u) >> bitcast<u32>(2u))];
    out_u002e_var_u002e_TEXCOORD0_ = _e54;
    out_u002e_var_u002e_TEXCOORD1_ = (select(0u, 1u, (bitcast<f32>(_e161) < 0f)) | (u32(bitcast<f32>(_e170)) << bitcast<u32>(1u)));
    global_1 = ((((_e142[0] * _e140.x) + (_e142[1] * _e140.y)) + (_e142[2] * _e140.z)) + _e142[3]);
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
