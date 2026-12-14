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
    cascade_index: u32,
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
    var phi_98_: vec2<f32>;
    var phi_99_: vec3<f32>;

    let _e25 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e26 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e27 = global;
    let _e29 = parameters.cascade_index;
    let _e32 = parameters.first_transform;
    let _e33 = min(_e32, 1023u);
    let _e37 = ((_e33 + min(_e27, (1023u - _e33))) * 96u);
    let _e43 = transform_table.member[((_e37 + 92u) >> bitcast<u32>(2u))];
    let _e44 = bitcast<f32>(_e43);
    phi_98_ = _e26;
    phi_99_ = _e25;
    if (_e44 >= 1f) {
        let _e53 = vec3<f32>(_e25.x, mix(_e25.y, _e26.x, (_e44 - 1f)), _e25.z);
        phi_98_ = (_e53.xz * _e26.y);
        phi_99_ = _e53;
    }
    let _e58 = phi_98_;
    let _e60 = phi_99_;
    let _e62 = (_e37 >> bitcast<u32>(2u));
    let _e65 = transform_table.member[_e62];
    let _e69 = transform_table.member[(_e62 + 1u)];
    let _e73 = transform_table.member[(_e62 + 2u)];
    let _e77 = transform_table.member[(_e62 + 3u)];
    let _e79 = bitcast<vec4<f32>>(vec4<u32>(_e65, _e69, _e73, _e77));
    let _e82 = ((_e37 + 16u) >> bitcast<u32>(2u));
    let _e85 = transform_table.member[_e82];
    let _e89 = transform_table.member[(_e82 + 1u)];
    let _e93 = transform_table.member[(_e82 + 2u)];
    let _e97 = transform_table.member[(_e82 + 3u)];
    let _e99 = bitcast<vec4<f32>>(vec4<u32>(_e85, _e89, _e93, _e97));
    let _e102 = ((_e37 + 32u) >> bitcast<u32>(2u));
    let _e105 = transform_table.member[_e102];
    let _e109 = transform_table.member[(_e102 + 1u)];
    let _e113 = transform_table.member[(_e102 + 2u)];
    let _e117 = transform_table.member[(_e102 + 3u)];
    let _e119 = bitcast<vec4<f32>>(vec4<u32>(_e105, _e109, _e113, _e117));
    let _e144 = ((((vec3<f32>(_e79.x, _e99.x, _e119.x) * _e60.x) + (vec3<f32>(_e79.y, _e99.y, _e119.y) * _e60.y)) + (vec3<f32>(_e79.z, _e99.z, _e119.z) * _e60.z)) + vec3<f32>(_e79.w, _e99.w, _e119.w));
    let _e147 = camera.shadow_view_projection[min(_e29, 3u)];
    let _e166 = transform_table.member[((_e37 + 60u) >> bitcast<u32>(2u))];
    out_u002e_var_u002e_TEXCOORD0_ = _e58;
    out_u002e_var_u002e_TEXCOORD1_ = select(0u, 1u, (bitcast<f32>(_e166) < 0f));
    global_1 = ((((_e147[0] * _e144.x) + (_e147[1] * _e144.y)) + (_e147[2] * _e144.z)) + _e147[3]);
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
