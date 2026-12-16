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
    var phi_125_: vec2<f32>;
    var phi_126_: vec2<f32>;
    var phi_127_: vec2<f32>;
    var phi_128_: vec3<f32>;

    let _e28 = in_u002e_var_u002e_TEXCOORD0_1;
    let _e29 = in_u002e_var_u002e_TEXCOORD3_1;
    let _e30 = global;
    let _e32 = parameters.cascade_index;
    let _e35 = parameters.first_transform;
    let _e36 = min(_e35, 1023u);
    let _e40 = ((_e36 + min(_e30, (1023u - _e36))) * 96u);
    let _e46 = transform_table.member[((_e40 + 92u) >> bitcast<u32>(2u))];
    let _e47 = bitcast<f32>(_e46);
    if (_e47 >= 1f) {
        let _e56 = vec3<f32>(_e28.x, mix(_e28.y, _e29.x, (_e47 - 1f)), _e28.z);
        phi_127_ = (_e56.xz * _e29.y);
        phi_128_ = _e56;
    } else {
        phi_126_ = _e29;
        if (_e47 < 0f) {
            let _e63 = u32(min(-(_e47), 4351f));
            switch bitcast<i32>(0u) {
                default: {
                    if (_e63 == 0u) {
                        phi_125_ = _e29;
                        break;
                    }
                    phi_125_ = ((_e29 + vec2<f32>(f32((_e63 & 15u)), f32(((_e63 >> bitcast<u32>(4u)) & 15u)))) / vec2(f32(max((_e63 >> bitcast<u32>(8u)), 1u))));
                    break;
                }
            }
            let _e81 = phi_125_;
            phi_126_ = _e81;
        }
        let _e83 = phi_126_;
        phi_127_ = _e83;
        phi_128_ = _e28;
    }
    let _e85 = phi_127_;
    let _e87 = phi_128_;
    let _e89 = (_e40 >> bitcast<u32>(2u));
    let _e92 = transform_table.member[_e89];
    let _e96 = transform_table.member[(_e89 + 1u)];
    let _e100 = transform_table.member[(_e89 + 2u)];
    let _e104 = transform_table.member[(_e89 + 3u)];
    let _e106 = bitcast<vec4<f32>>(vec4<u32>(_e92, _e96, _e100, _e104));
    let _e109 = ((_e40 + 16u) >> bitcast<u32>(2u));
    let _e112 = transform_table.member[_e109];
    let _e116 = transform_table.member[(_e109 + 1u)];
    let _e120 = transform_table.member[(_e109 + 2u)];
    let _e124 = transform_table.member[(_e109 + 3u)];
    let _e126 = bitcast<vec4<f32>>(vec4<u32>(_e112, _e116, _e120, _e124));
    let _e129 = ((_e40 + 32u) >> bitcast<u32>(2u));
    let _e132 = transform_table.member[_e129];
    let _e136 = transform_table.member[(_e129 + 1u)];
    let _e140 = transform_table.member[(_e129 + 2u)];
    let _e144 = transform_table.member[(_e129 + 3u)];
    let _e146 = bitcast<vec4<f32>>(vec4<u32>(_e132, _e136, _e140, _e144));
    let _e171 = ((((vec3<f32>(_e106.x, _e126.x, _e146.x) * _e87.x) + (vec3<f32>(_e106.y, _e126.y, _e146.y) * _e87.y)) + (vec3<f32>(_e106.z, _e126.z, _e146.z) * _e87.z)) + vec3<f32>(_e106.w, _e126.w, _e146.w));
    let _e174 = camera.shadow_view_projection[min(_e32, 3u)];
    let _e193 = transform_table.member[((_e40 + 60u) >> bitcast<u32>(2u))];
    out_u002e_var_u002e_TEXCOORD0_ = _e85;
    out_u002e_var_u002e_TEXCOORD1_ = select(0u, 1u, (bitcast<f32>(_e193) < 0f));
    global_1 = ((((_e174[0] * _e171.x) + (_e174[1] * _e171.y)) + (_e174[2] * _e171.z)) + _e174[3]);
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
