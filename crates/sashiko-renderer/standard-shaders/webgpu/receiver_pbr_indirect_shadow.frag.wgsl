@binding(5) @group(0) var shadow_table_0 : texture_2d<f32>;

struct MaterialData_std140_0
{
    @align(16) base_factor_0 : vec4<f32>,
    @align(16) emissive_normal_scale_0 : vec4<f32>,
    @align(16) metallic_roughness_occlusion_cutoff_0 : vec4<f32>,
    @align(16) flags_0 : vec4<u32>,
};

@binding(1) @group(0) var<uniform> material_0 : MaterialData_std140_0;
@binding(0) @group(1) var base_image_0 : texture_2d<f32>;

@binding(4) @group(1) var material_sampler_0 : sampler;

struct _MatrixStorage_float4x4std140_0
{
    @align(16) data_0 : array<vec4<f32>, i32(4)>,
};

struct _Array_std140_matrixx3Cfloatx2C4x2C4x3E4_0
{
    @align(16) data_1 : array<_MatrixStorage_float4x4std140_0, i32(4)>,
};

struct CameraData_std140_0
{
    @align(16) view_projection_0 : _MatrixStorage_float4x4std140_0,
    @align(16) eye_0 : vec4<f32>,
    @align(16) light_direction_0 : vec4<f32>,
    @align(16) light_color_0 : vec4<f32>,
    @align(16) environment_0 : vec4<f32>,
    @align(16) shadow_view_projection_0 : _Array_std140_matrixx3Cfloatx2C4x2C4x3E4_0,
    @align(16) shadow_splits_0 : vec4<f32>,
    @align(16) shadow_texel_world_0 : vec4<f32>,
    @align(16) shadow_depth_scale_0 : vec4<f32>,
    @align(16) camera_forward_blend_0 : vec4<f32>,
    @align(16) shadow_bias_0 : vec4<f32>,
};

@binding(0) @group(0) var<uniform> camera_0 : CameraData_std140_0;
fn isnan_0( x_0 : f32) -> bool
{
    var _S1 : u32 = (bitcast<u32>((x_0)));
    var _S2 : u32 = (_S1 & (u32(8388607)));
    var _S3 : bool;
    if(((((_S1 >> (u32(23)))) & (u32(255)))) == u32(255))
    {
        _S3 = _S2 != u32(0);
    }
    else
    {
        _S3 = false;
    }
    return _S3;
}

fn rsqrt_0( x_1 : f32) -> f32
{
    return 1.0f / sqrt(x_1);
}

fn unit_or_0( value_0 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_0, value_0);
    var _S4 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S4 = value_0 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S4 = fallback_0;
    }
    return _S4;
}

struct UvGradient_0
{
     uv_0 : vec2<f32>,
     dx_0 : vec2<f32>,
     dy_0 : vec2<f32>,
};

fn UvGradient_x24init_0( uv_1 : vec2<f32>,  dx_1 : vec2<f32>,  dy_1 : vec2<f32>) -> UvGradient_0
{
    var _S5 : UvGradient_0;
    _S5.uv_0 = uv_1;
    _S5.dx_0 = dx_1;
    _S5.dy_0 = dy_1;
    return _S5;
}

fn material_uv_gradient_0( uv_2 : vec2<f32>) -> UvGradient_0
{
    var _S6 : vec2<f32> = (dpdxCoarse((uv_2)));
    var _S7 : vec2<f32> = (dpdyCoarse((uv_2)));
    return UvGradient_x24init_0(uv_2, _S6, _S7);
}

fn shadow_texel_0( at_0 : u32,  width_0 : u32) -> vec4<f32>
{
    var _S8 : u32 = at_0 % width_0;
    var _S9 : i32 = i32(_S8);
    var _S10 : u32 = at_0 / width_0;
    var _S11 : vec3<i32> = vec3<i32>(_S9, i32(_S10), i32(0));
    return (textureLoad((shadow_table_0), ((_S11)).xy, ((_S11)).z));
}

fn vt_word_0( atlas_0 : texture_2d<f32>,  dims_0 : vec2<u32>,  word_0 : u32,  kind_0 : u32) -> u32
{
    var _S12 : bool;
    if(kind_0 >= u32(3))
    {
        _S12 = kind_0 <= u32(5);
    }
    else
    {
        _S12 = false;
    }
    var edge_0 : u32;
    if(_S12)
    {
        edge_0 = u32(4);
    }
    else
    {
        edge_0 = u32(1);
    }
    var _S13 : u32 = word_0 * edge_0;
    var _S14 : u32 = dims_0.x;
    var _S15 : u32 = _S13 / _S14;
    var _S16 : u32 = dims_0.y;
    var _S17 : u32 = min((_S15 + u32(1)) * edge_0, _S16);
    var _S18 : u32 = _S13 % _S14;
    var _S19 : vec3<i32> = vec3<i32>(i32(_S18), i32(_S16 - _S17), i32(0));
    var v_0 : vec4<f32> = (textureLoad((atlas_0), ((_S19)).xy, ((_S19)).z));
    if(kind_0 == u32(6))
    {
        return u32(clamp(v_0.x, 0.0f, 65535.0f));
    }
    var c_0 : vec3<f32> = saturate(v_0.xyz);
    if(kind_0 == u32(2))
    {
        _S12 = true;
    }
    else
    {
        _S12 = kind_0 == u32(4);
    }
    var c_1 : vec3<f32>;
    if(_S12)
    {
        c_1 = mix(c_0 * vec3<f32>(12.92000007629394531f), vec3<f32>(1.0549999475479126f) * pow(c_0, vec3<f32>(0.4166666567325592f)) - vec3<f32>(0.05499999970197678f), step(vec3<f32>(0.00313080009073019f), c_0));
    }
    else
    {
        c_1 = c_0;
    }
    if(kind_0 == u32(3))
    {
        _S12 = true;
    }
    else
    {
        _S12 = kind_0 == u32(4);
    }
    if(_S12)
    {
        var _S20 : vec3<u32> = vec3<u32>(round(c_1 * vec3<f32>(31.0f, 63.0f, 31.0f)));
        return ((((((_S20.x) << (u32(11)))) | ((((_S20.y) << (u32(5))))))) | ((_S20.z)));
    }
    var _S21 : vec2<u32> = vec2<u32>(round(c_1.xy * vec2<f32>(255.0f)));
    return ((_S21.x) | ((((_S21.y) << (u32(8))))));
}

fn vt_position_0( atlas_1 : texture_2d<f32>,  dims_1 : vec2<u32>,  tag_0 : u32,  directory_0 : u32,  uv_3 : vec2<f32>,  dx_2 : vec2<f32>,  dy_2 : vec2<f32>) -> vec2<f32>
{
    var kind_1 : u32 = (tag_0 & (u32(7)));
    var _S22 : u32 = vt_word_0(atlas_1, dims_1, directory_0, kind_1);
    var _S23 : u32 = vt_word_0(atlas_1, dims_1, directory_0 + u32(1), kind_1);
    var _S24 : vec2<u32> = vec2<u32>(u32(1));
    var pixels_0 : vec2<u32> = max(vec2<u32>(_S22, _S23), _S24);
    var _S25 : vec2<f32> = vec2<f32>(pixels_0);
    var _S26 : vec2<f32> = dx_2 * _S25;
    var _S27 : vec2<f32> = dy_2 * _S25;
    var _S28 : u32 = u32(clamp(0.5f * log2(max(1.0f, max(dot(_S26, _S26), dot(_S27, _S27)))), 0.0f, 10.0f));
    var _S29 : u32 = (tag_0 & (u32(8)));
    var _S30 : f32;
    if(_S29 != u32(0))
    {
        _S30 = fract(uv_3.x);
    }
    else
    {
        _S30 = saturate(uv_3.x);
    }
    var _S31 : u32 = (tag_0 & (u32(16)));
    var _S32 : f32;
    if(_S31 != u32(0))
    {
        _S32 = fract(uv_3.y);
    }
    else
    {
        _S32 = saturate(uv_3.y);
    }
    var unit_0 : vec2<f32> = vec2<f32>(_S30, _S32);
    var _S33 : vec2<u32> = vec2<u32>(u32(120));
    var _S34 : vec2<u32> = (pixels_0 + vec2<u32>(u32(119))) / _S33;
    var _S35 : vec2<u32> = vec2<u32>(u32(1));
    var _S36 : vec2<u32> = min(vec2<u32>(unit_0 * _S25), pixels_0 - _S35) / _S33;
    var _S37 : u32 = directory_0 + u32(2);
    var tiles_0 : vec2<u32> = _S34;
    var mip_0 : u32 = u32(0);
    var start_0 : u32 = _S37;
    for(;;)
    {
        if(mip_0 <= u32(10))
        {
        }
        else
        {
            break;
        }
        var root_0 : bool = (all((tiles_0 == _S35)));
        var _S38 : bool;
        if(mip_0 >= _S28)
        {
            _S38 = true;
        }
        else
        {
            _S38 = root_0;
        }
        if(_S38)
        {
            var size_0 : vec2<u32> = max((pixels_0 >> (vec2<u32>(mip_0))), _S24);
            var pos_0 : vec2<f32> = unit_0 * vec2<f32>(size_0);
            var tile_0 : vec2<u32> = (_S36 >> (vec2<u32>(mip_0)));
            var _S39 : bool;
            if(root_0)
            {
                _S39 = kind_1 != u32(6);
            }
            else
            {
                _S39 = false;
            }
            var entry_0 : u32;
            if(_S39)
            {
                entry_0 = u32(1);
            }
            else
            {
                var _S40 : u32 = vt_word_0(atlas_1, dims_1, start_0 + tile_0.y * tiles_0.x + tile_0.x, kind_1);
                entry_0 = _S40;
            }
            if(entry_0 != u32(0))
            {
                var _S41 : u32 = max(dims_1.x / u32(128), u32(1));
                var _S42 : u32 = entry_0 - u32(1);
                var _S43 : u32 = _S42 % _S41;
                var _S44 : u32 = _S42 / _S41;
                var origin_0 : vec2<u32> = vec2<u32>(_S43, _S44) * vec2<u32>(u32(128));
                if(kind_1 != u32(6))
                {
                    if(_S29 == u32(0))
                    {
                        pos_0[i32(0)] = clamp(pos_0.x, 0.5f, f32(size_0.x) - 0.5f);
                    }
                    if(_S31 == u32(0))
                    {
                        pos_0[i32(1)] = clamp(pos_0.y, 0.5f, f32(size_0.y) - 0.5f);
                    }
                }
                return vec2<f32>(origin_0 + vec2<u32>(u32(4))) + pos_0 - vec2<f32>(tile_0 * _S33);
            }
        }
        var start_1 : u32 = start_0 + tiles_0.x * tiles_0.y;
        var _S45 : vec2<u32> = ((tiles_0 + _S35) >> (_S35));
        var mip_1 : u32 = mip_0 + u32(1);
        tiles_0 = _S45;
        mip_0 = mip_1;
        start_0 = start_1;
    }
    return vec2<f32>(4.5f, 4.5f);
}

fn material_texel_0( tex_0 : texture_2d<f32>,  state_0 : sampler,  flags_1 : u32,  uv_4 : vec2<f32>,  dx_3 : vec2<f32>,  dy_3 : vec2<f32>) -> vec4<f32>
{
    var tag_1 : u32 = (flags_1 & (u32(31)));
    if(tag_1 == u32(0))
    {
        return (textureSampleGrad((tex_0), (state_0), (uv_4), (dx_3), (dy_3)));
    }
    var dims_2 : vec2<u32>;
    var _S46 : u32 = dims_2[i32(0)];
    var _S47 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((tex_0));((_S46)) = dim.x;((_S47)) = dim.y;};
    dims_2[i32(0)] = _S46;
    dims_2[i32(1)] = _S47;
    var _S48 : vec2<f32> = vt_position_0(tex_0, dims_2, tag_1, u32(0), uv_4, dx_3, dy_3);
    return (textureSampleLevel((tex_0), (state_0), (_S48 / vec2<f32>(dims_2)), (0.0f)));
}

struct Surface_0
{
     base_color_0 : vec3<f32>,
     normal_0 : vec3<f32>,
     geometric_normal_0 : vec3<f32>,
     emissive_0 : vec3<f32>,
     metallic_0 : f32,
     roughness_0 : f32,
     diffuse_model_0 : u32,
     diffuse_roughness_0 : f32,
     occlusion_0 : f32,
     leaf_cluster_0 : bool,
     transmission_0 : f32,
     lightmapped_reflection_0 : bool,
     sky_visibility_0 : f32,
};

struct MaterialSample_0
{
     surface_0 : Surface_0,
     output_alpha_0 : f32,
};

fn sample_material_0( world_normal_0 : vec3<f32>,  world_tangent_0 : vec4<f32>,  texcoord_0 : vec2<f32>,  front_facing_0 : bool,  pixel_scale_0 : vec2<f32>) -> MaterialSample_0
{
    var grad_0 : UvGradient_0 = material_uv_gradient_0(texcoord_0);
    var dx_4 : vec2<f32> = grad_0.dx_0 * vec2<f32>(pixel_scale_0.x);
    var dy_4 : vec2<f32> = grad_0.dy_0 * vec2<f32>(pixel_scale_0.y);
    var _S49 : bool;
    if(!front_facing_0)
    {
        _S49 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S49 = false;
    }
    if(_S49)
    {
        discard;
    }
    var _S50 : vec4<f32> = vec4<f32>(1.0f);
    var base_0 : vec4<f32>;
    if((((material_0.flags_0.z) & (u32(255)))) < u32(3))
    {
        var base_1 : vec4<f32> = material_0.base_factor_0;
        if((((material_0.flags_0.w) & (u32(16)))) == u32(0))
        {
            var _S51 : vec4<f32> = material_texel_0(base_image_0, material_sampler_0, ((material_0.flags_0.z) >> (u32(8))), texcoord_0, dx_4, dy_4);
            base_0 = base_1 * _S51;
        }
        else
        {
            base_0 = base_1;
        }
    }
    else
    {
        base_0 = _S50;
    }
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S49 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S49 = false;
    }
    if(_S49)
    {
        _S49 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S49 = alpha_0 <= 0.0f;
        }
        else
        {
            _S49 = false;
        }
    }
    if(_S49)
    {
        discard;
    }
    var _S52 : vec3<f32> = vec3<f32>(0.0f);
    var _S53 : Surface_0 = Surface_0( _S52, _S52, _S52, _S52, 0.0f, 0.0f, u32(0), 0.0f, 0.0f, false, 0.0f, false, 0.0f );
    var result_0 : MaterialSample_0;
    result_0.surface_0 = _S53;
    result_0.output_alpha_0 = 0.0f;
    var geometric_0 : vec3<f32> = unit_or_0(world_normal_0, vec3<f32>(0.0f, 0.0f, 1.0f));
    result_0.surface_0.leaf_cluster_0 = (((material_0.flags_0.w) & (u32(8)))) != u32(0);
    var _S54 : vec3<f32>;
    if(front_facing_0)
    {
        _S54 = geometric_0;
    }
    else
    {
        _S54 = (vec3<f32>(0) - geometric_0);
    }
    result_0.surface_0.geometric_normal_0 = _S54;
    return result_0;
}

fn leaf_receiver_0( surface_1 : ptr<function, Surface_0>,  plane_0 : vec3<f32>,  to_eye_0 : vec3<f32>)
{
    var _S55 : bool;
    if((*surface_1).leaf_cluster_0)
    {
        _S55 = (dot(plane_0, plane_0)) > 0.0f;
    }
    else
    {
        _S55 = false;
    }
    if(_S55)
    {
        var _S56 : vec3<f32>;
        if((dot(plane_0, to_eye_0)) < 0.0f)
        {
            _S56 = (vec3<f32>(0) - plane_0);
        }
        else
        {
            _S56 = plane_0;
        }
        (*surface_1).geometric_normal_0 = _S56;
    }
    return;
}

fn indirect_visibility_0( position_0 : vec3<f32>,  normal_1 : vec3<f32>,  pixel_0 : vec2<f32>) -> f32
{
    var width_1 : u32;
    var height_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_1)) = dim.x;((height_0)) = dim.y;};
    var texels_0 : u32 = width_1 * height_0;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S57 : vec4<f32> = shadow_texel_0(u32(0), width_1);
    var _S58 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S57.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S59 : vec4<f32> = shadow_texel_0(u32(1) + _S58.y * u32(16) + _S58.x, width_1);
    var range_0 : vec2<f32> = _S59.xy;
    var _S60 : u32 = texels_0 * u32(4);
    var _S61 : u32 = min(u32(range_0.x), _S60);
    var _S62 : u32 = min(u32(range_0.y), _S60 - _S61);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S62)
        {
        }
        else
        {
            break;
        }
        var word_1 : u32 = _S61 + j_0;
        var _S63 : vec4<f32> = shadow_texel_0(word_1 / u32(4), width_1);
        var _S64 : u32 = min(u32(_S63[word_1 % u32(4)]), texels_0 - u32(3));
        var a_0 : vec4<f32> = shadow_texel_0(_S64, width_1);
        var _S65 : vec4<f32> = shadow_texel_0(_S64 + u32(1), width_1);
        var _S66 : vec3<f32> = a_0.xyz;
        var segment_0 : vec3<f32> = _S65.xyz - _S66;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S64 + u32(2), width_1);
        var delta_0 : vec3<f32> = _S66 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S66, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S67 : f32 = a_0.w;
        var _S68 : bool;
        if(distance_0 >= (6.0f * _S67))
        {
            _S68 = true;
        }
        else
        {
            _S68 = (dot(delta_0, normal_1)) <= (- _S67);
        }
        if(_S68)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S69 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S69);
        var ratio_0 : f32 = saturate(_S67 / _S69);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S67)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_1)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S70 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S70 = 1.0f;
    }
    else
    {
        _S70 = -1.0f;
    }
    var _S71 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S71 = 1.0f;
    }
    else
    {
        _S71 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S70, _S71);
}

fn oct_encode_0( direction_0 : vec3<f32>) -> vec2<f32>
{
    var _S72 : f32 = direction_0.z;
    var oct_0 : vec2<f32> = direction_0.xy / vec2<f32>(max(abs(direction_0.x) + abs(direction_0.y) + abs(_S72), 9.99999968265522539e-21f));
    var _S73 : vec2<f32>;
    if(_S72 >= 0.0f)
    {
        _S73 = oct_0;
    }
    else
    {
        _S73 = oct_wrap_0(oct_0);
    }
    return _S73;
}

fn isnan_1( x_2 : vec2<f32>) -> vec2<bool>
{
    var result_1 : vec2<bool>;
    var i_0 : i32 = i32(0);
    for(;;)
    {
        if(i_0 < i32(2))
        {
        }
        else
        {
            break;
        }
        result_1[i_0] = isnan_0(x_2[i_0]);
        i_0 = i_0 + i32(1);
    }
    return result_1;
}

fn pack_geometric_normal_0( direction_1 : vec3<f32>) -> f32
{
    var _S74 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_0 : vec2<f32> = oct_encode_0(direction_1) * _S74 + _S74;
    var encoded_1 : vec2<f32>;
    if((any((isnan_1(encoded_0)))))
    {
        encoded_1 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_1 = encoded_0;
    }
    var _S75 : vec2<u32> = vec2<u32>(round(clamp(encoded_1, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S75.x + (((_S75.y) << (u32(7)))))).x);
}

fn half_receiver_0( position_1 : vec3<f32>,  normal_2 : vec3<f32>,  pixel_1 : vec3<f32>) -> vec4<f32>
{
    var _S76 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var full_extent_0 : vec2<f32> = _S76.zw;
    var scaled_depth_0 : f32 = pixel_1.z * 1024.0f;
    var _S77 : f32 = indirect_visibility_0(position_1, normal_2, pixel_1.xy * full_extent_0 / ceil(full_extent_0 * vec2<f32>(0.5f)));
    return vec4<f32>(_S77, floor(scaled_depth_0), fract(scaled_depth_0), pack_geometric_normal_0(normal_2));
}

struct pixelOutput_0
{
    @location(0) output_0 : vec4<f32>,
};

struct pixelInput_0
{
    @location(0) world_position_0 : vec3<f32>,
    @location(1) world_normal_1 : vec3<f32>,
    @location(2) world_tangent_1 : vec4<f32>,
    @location(3) texcoord_1 : vec2<f32>,
    @location(5) lightmap_uv_0 : vec2<f32>,
    @interpolate(flat) @location(6) lightmap_slot_0 : u32,
};

@fragment
fn main( _S78 : pixelInput_0, @builtin(position) pixel_2 : vec4<f32>, @builtin(front_facing) front_facing_1 : bool) -> pixelOutput_0
{
    var receiver_plane_0 : vec3<f32> = unit_or_0(cross(dpdx(_S78.world_position_0), dpdy(_S78.world_position_0)), vec3<f32>(0.0f, 0.0f, 0.0f));
    var lightmap_0 : UvGradient_0 = material_uv_gradient_0(_S78.lightmap_uv_0);
    var _S79 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var _S80 : vec2<f32> = ceil(_S79.zw * vec2<f32>(0.5f));
    var _S81 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var sampled_0 : MaterialSample_0 = sample_material_0(_S78.world_normal_1, _S78.world_tangent_1, _S78.texcoord_1, front_facing_1, _S80 / _S81.zw);
    var surface_2 : Surface_0 = sampled_0.surface_0;
    var _S82 : vec3<f32>;
    if((camera_0.light_color_0.w) > 0.0f)
    {
        _S82 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
    }
    else
    {
        _S82 = camera_0.eye_0.xyz - _S78.world_position_0;
    }
    leaf_receiver_0(&(surface_2), receiver_plane_0, _S82);
    if((_S78.lightmap_slot_0) == u32(0))
    {
        discard;
    }
    var _S83 : vec4<f32> = half_receiver_0(_S78.world_position_0, surface_2.geometric_normal_0, pixel_2.xyz);
    var _S84 : pixelOutput_0 = pixelOutput_0( _S83 );
    return _S84;
}
