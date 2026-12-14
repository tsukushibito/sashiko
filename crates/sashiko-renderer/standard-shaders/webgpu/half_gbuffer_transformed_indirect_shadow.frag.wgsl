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

@binding(2) @group(1) var orm_image_0 : texture_2d<f32>;

@binding(6) @group(1) var orm_sampler_0 : sampler;

@binding(1) @group(1) var normal_image_0 : texture_2d<f32>;

@binding(5) @group(1) var normal_sampler_0 : sampler;

@binding(3) @group(1) var emissive_image_0 : texture_2d<f32>;

@binding(7) @group(1) var emissive_sampler_0 : sampler;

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
@binding(0) @group(2) var irradiance_image_0 : texture_2d<f32>;

@binding(6) @group(0) var half_shadow_0 : texture_2d<f32>;

@binding(5) @group(0) var shadow_table_0 : texture_2d<f32>;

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

fn max_direction_magnitude_0( value_0 : vec3<f32>) -> u32
{
    var magnitude_0 : vec3<u32> = ((bitcast<vec3<u32>>((value_0))) & (vec3<u32>(u32(2147483647))));
    return max(max(magnitude_0.x, magnitude_0.y), magnitude_0.z);
}

fn extreme_direction_shift_0( magnitude_1 : u32) -> i32
{
    var _S4 : bool;
    if(magnitude_1 == u32(0))
    {
        _S4 = true;
    }
    else
    {
        _S4 = magnitude_1 >= u32(2139095040);
    }
    if(_S4)
    {
        _S4 = true;
    }
    else
    {
        if(magnitude_1 >= (bitcast<u32>((9.99999993922529029e-09f))))
        {
            _S4 = magnitude_1 <= (bitcast<u32>((1.0e+08f)));
        }
        else
        {
            _S4 = false;
        }
    }
    if(_S4)
    {
        return i32(0);
    }
    return clamp(i32(127) - i32((magnitude_1 >> (u32(23)))), i32(-126), i32(126));
}

fn shift_direction_0( value_1 : vec3<f32>,  shift_0 : i32) -> vec3<f32>
{
    var scaled_0 : vec3<f32> = value_1 * vec3<f32>((bitcast<f32>(((u32(shift_0 + i32(127)) << (u32(23)))))));
    if(shift_0 <= i32(22))
    {
        return scaled_0;
    }
    var bits_0 : vec3<u32> = (bitcast<vec3<u32>>((value_1)));
    return select(scaled_0, (bitcast<vec3<f32>>((((bitcast<vec3<u32>>((vec3<f32>((bits_0 & (vec3<u32>(u32(8388607))))) * vec3<f32>((bitcast<f32>(((u32(shift_0 - i32(22)) << (u32(23)))))))))) | (((bits_0 & (vec3<u32>(u32(2147483648)))))))))), ((bits_0 & (vec3<u32>(u32(2139095040))))) == vec3<u32>(u32(0)));
}

fn scale_extreme_direction_0( value_2 : vec3<f32>) -> vec3<f32>
{
    var shift_1 : i32 = extreme_direction_shift_0(max_direction_magnitude_0(value_2));
    var _S5 : vec3<f32>;
    if(shift_1 == i32(0))
    {
        _S5 = value_2;
    }
    else
    {
        _S5 = shift_direction_0(value_2, shift_1);
    }
    return _S5;
}

fn rsqrt_0( x_1 : f32) -> f32
{
    return 1.0f / sqrt(x_1);
}

fn unit_or_0( value_3 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_3, value_3);
    var _S6 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S6 = value_3 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S6 = fallback_0;
    }
    return _S6;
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
     lightmapped_reflection_0 : bool,
     sky_visibility_0 : f32,
};

struct MaterialSample_0
{
     surface_0 : Surface_0,
     output_alpha_0 : f32,
};

fn sample_material_0( world_normal_0 : vec3<f32>,  world_tangent_0 : vec4<f32>,  texcoord_0 : vec2<f32>,  front_facing_0 : bool) -> MaterialSample_0
{
    var _S7 : vec4<f32> = world_tangent_0;
    var dx_0 : vec2<f32> = dpdx(texcoord_0);
    var dy_0 : vec2<f32> = dpdy(texcoord_0);
    var _S8 : bool;
    if(!front_facing_0)
    {
        _S8 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S8 = false;
    }
    if(_S8)
    {
        discard;
    }
    var base_0 : vec4<f32> = material_0.base_factor_0 * (textureSampleGrad((base_image_0), (material_sampler_0), (texcoord_0), (dx_0), (dy_0)));
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S8 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S8 = false;
    }
    if(_S8)
    {
        _S8 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S8 = alpha_0 <= 0.0f;
        }
        else
        {
            _S8 = false;
        }
    }
    if(_S8)
    {
        discard;
    }
    var result_0 : MaterialSample_0;
    result_0.surface_0.base_color_0 = base_0.xyz;
    var _S9 : f32;
    if(alpha_mode_0 == u32(2))
    {
        _S9 = alpha_0;
    }
    else
    {
        _S9 = 1.0f;
    }
    result_0.output_alpha_0 = _S9;
    var orm_0 : vec3<f32> = (textureSampleGrad((orm_image_0), (orm_sampler_0), (texcoord_0), (dx_0), (dy_0))).xyz;
    result_0.surface_0.metallic_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.x * orm_0.z, 0.0f, 1.0f);
    result_0.surface_0.roughness_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.y * orm_0.y, 0.0f, 1.0f);
    result_0.surface_0.diffuse_model_0 = ((material_0.flags_0.w) & (u32(3)));
    if((((material_0.flags_0.w) & (u32(4)))) != u32(0))
    {
        _S9 = f32(((material_0.flags_0.w) >> (u32(8)))) / 65535.0f;
    }
    else
    {
        _S9 = result_0.surface_0.roughness_0;
    }
    result_0.surface_0.diffuse_roughness_0 = _S9;
    result_0.surface_0.occlusion_0 = mix(1.0f, orm_0.x, clamp(material_0.metallic_roughness_occlusion_cutoff_0.z, 0.0f, 1.0f));
    var _S10 : vec3<f32> = scale_extreme_direction_0(world_normal_0);
    var _S11 : vec3<f32> = scale_extreme_direction_0(_S7.xyz);
    _S7.x = _S11.x;
    _S7.y = _S11.y;
    _S7.z = _S11.z;
    const _S12 : vec3<f32> = vec3<f32>(0.0f, 0.0f, 1.0f);
    var n_0 : vec3<f32> = unit_or_0(_S10, _S12);
    var _S13 : vec3<f32>;
    if(front_facing_0)
    {
        _S13 = n_0;
    }
    else
    {
        _S13 = (vec3<f32>(0) - n_0);
    }
    result_0.surface_0.geometric_normal_0 = _S13;
    var _S14 : vec3<f32> = _S7.xyz - n_0 * vec3<f32>(dot(n_0, _S7.xyz));
    if((abs(n_0.z)) < 0.89999997615814209f)
    {
        _S13 = unit_or_0(cross(_S12, n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    else
    {
        _S13 = unit_or_0(cross(vec3<f32>(0.0f, 1.0f, 0.0f), n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    var t_0 : vec3<f32> = unit_or_0(_S14, _S13);
    var _S15 : vec3<f32> = cross(n_0, t_0);
    if((_S7.w) < 0.0f)
    {
        _S9 = -1.0f;
    }
    else
    {
        _S9 = 1.0f;
    }
    var b_0 : vec3<f32> = _S15 * vec3<f32>(_S9);
    var mapped_0 : vec3<f32> = (textureSampleGrad((normal_image_0), (normal_sampler_0), (texcoord_0), (dx_0), (dy_0))).xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f);
    if((material_0.flags_0.z) != u32(0))
    {
        if((material_0.flags_0.z) == u32(2))
        {
            mapped_0[i32(1)] = - mapped_0.y;
        }
        mapped_0[i32(2)] = sqrt(saturate(1.0f - dot(mapped_0.xy, mapped_0.xy)));
    }
    var _S16 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.emissive_normal_scale_0.w);
    mapped_0.x = _S16.x;
    mapped_0.y = _S16.y;
    var n_1 : vec3<f32> = unit_or_0(t_0 * vec3<f32>(mapped_0.x) + b_0 * vec3<f32>(mapped_0.y) + n_0 * vec3<f32>(mapped_0.z), n_0);
    if(front_facing_0)
    {
        _S13 = n_1;
    }
    else
    {
        _S13 = (vec3<f32>(0) - n_1);
    }
    result_0.surface_0.normal_0 = _S13;
    result_0.surface_0.emissive_0 = material_0.emissive_normal_scale_0.xyz * (textureSampleGrad((emissive_image_0), (emissive_sampler_0), (texcoord_0), (dx_0), (dy_0))).xyz;
    return result_0;
}

fn baked_debug_0() -> u32
{
    if((camera_0.shadow_bias_0.w) >= 16.0f)
    {
        return u32(0);
    }
    return u32(clamp(floor((camera_0.shadow_bias_0.w - 1.0f) * 0.5f), 0.0f, 3.0f));
}

fn probe_load_0( index_0 : u32,  dims_0 : vec2<u32>) -> vec4<f32>
{
    var _S17 : u32 = dims_0.x;
    var _S18 : u32 = min(index_0, _S17 * dims_0.y - u32(1));
    var _S19 : u32 = _S18 % _S17;
    var _S20 : i32 = i32(_S19);
    var _S21 : u32 = _S18 / _S17;
    var _S22 : vec3<i32> = vec3<i32>(_S20, i32(_S21), i32(0));
    return (textureLoad((irradiance_image_0), ((_S22)).xy, ((_S22)).z));
}

fn probe_index_0( value_4 : f32,  maximum_0 : u32) -> u32
{
    var _S23 : f32;
    if(value_4 >= 0.0f)
    {
        _S23 = min(value_4, f32(maximum_0));
    }
    else
    {
        _S23 = 0.0f;
    }
    return u32(_S23);
}

fn baked_blend_0() -> f32
{
    return saturate(camera_0.shadow_bias_0.w - 1.0f - 2.0f * f32(baked_debug_0()));
}

fn surface_texel_0( index_1 : u32,  dims_1 : vec2<u32>,  keys_0 : u32,  phase_0 : f32,  start_0 : u32) -> vec4<f32>
{
    var at_0 : u32 = start_0 + index_1 * keys_0 + u32(phase_0);
    var _S24 : vec4<f32> = probe_load_0(at_0, dims_1);
    var value_5 : vec4<f32> = _S24;
    var _S25 : f32 = fract(phase_0);
    if(_S25 > 0.0f)
    {
        var _S26 : vec3<f32> = value_5.xyz;
        var _S27 : vec4<f32> = probe_load_0(at_0 + u32(1), dims_1);
        var _S28 : vec3<f32> = mix(_S26, _S27.xyz, vec3<f32>(_S25));
        value_5.x = _S28.x;
        value_5.y = _S28.y;
        value_5.z = _S28.z;
    }
    return value_5;
}

fn filtered_sky_visibility_0( masks_0 : vec4<u32>,  t_1 : vec2<f32>,  reflected_0 : vec3<f32>,  normal_1 : vec3<f32>,  roughness_1 : f32) -> f32
{
    if((all((masks_0 == vec4<u32>(u32(0))))))
    {
        return 0.0f;
    }
    var _S29 : vec4<f32> = vec4<f32>(0.0f);
    var _S30 : f32 = roughness_1 * roughness_1;
    var _S31 : f32 = mix(32.0f, 1.0f, _S30);
    var _S32 : vec3<f32> = unit_or_0(mix(reflected_0, normal_1, vec3<f32>(_S30)), normal_1);
    var bit_0 : u32 = u32(0);
    var visible_0 : vec4<f32> = _S29;
    var total_0 : f32 = 0.0f;
    for(;;)
    {
        if(bit_0 < u32(24))
        {
        }
        else
        {
            break;
        }
        var _S33 : f32;
        if(((bit_0 & (u32(4)))) == u32(0))
        {
            _S33 = 1.0f;
        }
        else
        {
            _S33 = -1.0f;
        }
        var _S34 : f32;
        if(((bit_0 & (u32(2)))) == u32(0))
        {
            _S34 = 0.5f;
        }
        else
        {
            _S34 = -0.5f;
        }
        var _S35 : f32;
        if(((bit_0 & (u32(1)))) == u32(0))
        {
            _S35 = 0.5f;
        }
        else
        {
            _S35 = -0.5f;
        }
        var d_0 : vec3<f32> = vec3<f32>(_S33, _S34, _S35) * vec3<f32>(0.81649655103683472f);
        var d_1 : vec3<f32>;
        if(bit_0 < u32(8))
        {
            d_1 = d_0;
        }
        else
        {
            if(bit_0 < u32(16))
            {
                d_1 = d_0.zxy;
            }
            else
            {
                d_1 = d_0.yzx;
            }
        }
        var w_0 : f32;
        if((dot(normal_1, d_1)) > 0.0f)
        {
            w_0 = pow(saturate(dot(_S32, d_1)), _S31);
        }
        else
        {
            w_0 = 0.0f;
        }
        var visible_1 : vec4<f32> = visible_0 + vec4<f32>((((masks_0 >> (vec4<u32>(bit_0)))) & (vec4<u32>(u32(1))))) * vec4<f32>(w_0);
        var total_1 : f32 = total_0 + w_0;
        bit_0 = bit_0 + u32(1);
        visible_0 = visible_1;
        total_0 = total_1;
    }
    var _S36 : f32 = t_1.x;
    var _S37 : f32 = 1.0f - _S36;
    var _S38 : f32 = t_1.y;
    var _S39 : f32 = 1.0f - _S38;
    return saturate(dot(visible_0, vec4<f32>(_S37 * _S39, _S36 * _S39, _S37 * _S38, _S36 * _S38)) / max(total_0, 9.99999968265522539e-21f));
}

fn shadow_texel_0( at_1 : u32,  width_0 : u32) -> vec4<f32>
{
    var _S40 : u32 = at_1 % width_0;
    var _S41 : i32 = i32(_S40);
    var _S42 : u32 = at_1 / width_0;
    var _S43 : vec3<i32> = vec3<i32>(_S41, i32(_S42), i32(0));
    return (textureLoad((shadow_table_0), ((_S43)).xy, ((_S43)).z));
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S44 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S44 = 1.0f;
    }
    else
    {
        _S44 = -1.0f;
    }
    var _S45 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S45 = 1.0f;
    }
    else
    {
        _S45 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S44, _S45);
}

fn oct_decode_0( oct_0 : vec2<f32>) -> vec3<f32>
{
    var _S46 : vec3<f32> = vec3<f32>(oct_0, 1.0f - abs(oct_0.x) - abs(oct_0.y));
    var direction_0 : vec3<f32> = _S46;
    if((_S46.z) < 0.0f)
    {
        var _S47 : vec2<f32> = oct_wrap_0(oct_0);
        direction_0.x = _S47.x;
        direction_0.y = _S47.y;
    }
    return unit_or_0(direction_0, vec3<f32>(0.0f, 0.0f, 1.0f));
}

fn unpack_geometric_normal_0( encoded_0 : f32) -> vec3<f32>
{
    var packed_0 : u32 = (((pack2x16float(vec2f((encoded_0),0.0))) - u32(1024)) & (u32(16383)));
    return oct_decode_0(vec2<f32>(f32((packed_0 & (u32(127)))), f32((packed_0 >> (u32(7))))) * vec2<f32>(0.015748031437397f) - vec2<f32>(1.0f));
}

fn indirect_visibility_0( position_0 : vec3<f32>,  normal_2 : vec3<f32>,  pixel_0 : vec2<f32>) -> f32
{
    var width_1 : u32;
    var height_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_1)) = dim.x;((height_0)) = dim.y;};
    var texels_0 : u32 = width_1 * height_0;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S48 : vec4<f32> = shadow_texel_0(u32(0), width_1);
    var _S49 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S48.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S50 : vec4<f32> = shadow_texel_0(u32(1) + _S49.y * u32(16) + _S49.x, width_1);
    var range_0 : vec2<f32> = _S50.xy;
    var _S51 : u32 = texels_0 * u32(4);
    var _S52 : u32 = min(u32(range_0.x), _S51);
    var _S53 : u32 = min(u32(range_0.y), _S51 - _S52);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S53)
        {
        }
        else
        {
            break;
        }
        var word_0 : u32 = _S52 + j_0;
        var _S54 : vec4<f32> = shadow_texel_0(word_0 / u32(4), width_1);
        var _S55 : u32 = min(u32(_S54[word_0 % u32(4)]), texels_0 - u32(3));
        var a_0 : vec4<f32> = shadow_texel_0(_S55, width_1);
        var _S56 : vec4<f32> = shadow_texel_0(_S55 + u32(1), width_1);
        var _S57 : vec3<f32> = a_0.xyz;
        var segment_0 : vec3<f32> = _S56.xyz - _S57;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S55 + u32(2), width_1);
        var delta_0 : vec3<f32> = _S57 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S57, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S58 : f32 = a_0.w;
        var _S59 : bool;
        if(distance_0 >= (6.0f * _S58))
        {
            _S59 = true;
        }
        else
        {
            _S59 = (dot(delta_0, normal_2)) <= (- _S58);
        }
        if(_S59)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S60 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S60);
        var ratio_0 : f32 = saturate(_S58 / _S60);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S58)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_2)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn resolve_visibility_0( position_1 : vec3<f32>,  normal_3 : vec3<f32>,  pixel_1 : vec3<f32>,  slope_0 : vec2<f32>) -> f32
{
    var w_1 : u32;
    var h_0 : u32;
    {var dim = textureDimensions((half_shadow_0));((w_1)) = dim.x;((h_0)) = dim.y;};
    var _S61 : vec2<f32> = vec2<f32>(f32(w_1), f32(h_0));
    var _S62 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var scale_0 : vec2<f32> = _S61 / _S62.zw;
    var _S63 : vec2<f32> = pixel_1.xy;
    var _S64 : vec2<f32> = vec2<f32>(0.5f);
    var _S65 : vec2<f32> = _S63 * scale_0 - _S64;
    var tw_0 : u32;
    var th_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((tw_0)) = dim.x;((th_0)) = dim.y;};
    var _S66 : vec4<f32> = shadow_texel_0(u32(0), tw_0);
    var _S67 : vec2<u32> = vec2<u32>(clamp(_S63 * _S66.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S68 : u32 = u32(1) + _S67.y * u32(16) + _S67.x;
    var _S69 : bool;
    if(_S68 >= (tw_0 * th_0))
    {
        _S69 = true;
    }
    else
    {
        var _S70 : vec4<f32> = shadow_texel_0(_S68, tw_0);
        _S69 = (_S70.y) == 0.0f;
    }
    if(_S69)
    {
        return 1.0f;
    }
    var lowest_0 : f32 = 1.0f;
    var highest_0 : f32 = 0.0f;
    var y_0 : i32 = i32(0);
    var visibility_0 : f32 = 0.0f;
    var total_2 : f32 = 0.0f;
    for(;;)
    {
        if(y_0 < i32(2))
        {
        }
        else
        {
            break;
        }
        var lowest_1 : f32 = lowest_0;
        var highest_1 : f32 = highest_0;
        var x_2 : i32 = i32(0);
        var visibility_1 : f32 = visibility_0;
        var total_3 : f32 = total_2;
        for(;;)
        {
            if(x_2 < i32(2))
            {
            }
            else
            {
                break;
            }
            var texel_0 : vec2<i32> = clamp(vec2<i32>(floor(_S65)) + vec2<i32>(x_2, y_0), vec2<i32>(i32(0), i32(0)), vec2<i32>(i32(w_1 - u32(1)), i32(h_0 - u32(1))));
            var _S71 : vec3<i32> = vec3<i32>(texel_0, i32(0));
            var sample_0 : vec4<f32> = (textureLoad((half_shadow_0), ((_S71)).xy, ((_S71)).z));
            var z_0 : f32 = (sample_0.y + sample_0.z) / 1024.0f;
            var projected_0 : f32 = pixel_1.z + dot((vec2<f32>(texel_0) + _S64) / scale_0 - _S63, slope_0);
            var _S72 : f32 = sample_0.w;
            if(_S72 == 0.0f)
            {
                _S69 = true;
            }
            else
            {
                _S69 = (abs(z_0 - projected_0)) > 9.99999997475242708e-07f;
            }
            var _S73 : bool;
            if(_S69)
            {
                _S73 = true;
            }
            else
            {
                _S73 = (dot(normal_3, unpack_geometric_normal_0(_S72))) < 0.98000001907348633f;
            }
            if(_S73)
            {
                x_2 = x_2 + i32(1);
                continue;
            }
            var _S74 : vec2<f32> = fract(_S65);
            var weights_0 : vec2<f32> = mix(vec2<f32>(1.0f) - _S74, _S74, vec2<f32>(f32(x_2), f32(y_0)));
            var weight_0 : f32 = weights_0.x * weights_0.y;
            var _S75 : f32 = sample_0.x;
            var visibility_2 : f32 = visibility_1 + _S75 * weight_0;
            var total_4 : f32 = total_3 + weight_0;
            var _S76 : f32 = max(highest_1, _S75);
            lowest_1 = min(lowest_1, _S75);
            highest_1 = _S76;
            visibility_1 = visibility_2;
            total_3 = total_4;
            x_2 = x_2 + i32(1);
        }
        var y_1 : i32 = y_0 + i32(1);
        lowest_0 = lowest_1;
        highest_0 = highest_1;
        y_0 = y_1;
        visibility_0 = visibility_1;
        total_2 = total_3;
    }
    if(total_2 > 0.0f)
    {
        _S69 = (highest_0 - lowest_0) < 0.10000000149011612f;
    }
    else
    {
        _S69 = false;
    }
    if(_S69)
    {
        return visibility_0 / total_2;
    }
    var _S77 : f32 = indirect_visibility_0(position_1, normal_3, _S63);
    return _S77;
}

fn apply_lightmap_0( s_0 : ptr<function, Surface_0>,  slot_0 : u32,  front_0 : bool,  uv_0 : vec2<f32>,  position_2 : vec3<f32>,  pixel_2 : vec3<f32>,  depth_slope_0 : vec2<f32>)
{
    (*s_0).lightmapped_reflection_0 = false;
    (*s_0).sky_visibility_0 = 1.0f;
    var _S78 : u32 = baked_debug_0();
    if(_S78 > u32(0))
    {
        (*s_0).occlusion_0 = 1.0f;
        (*s_0).emissive_0 = vec3<f32>(0.0f);
    }
    var _S79 : bool;
    if(slot_0 == u32(0))
    {
        _S79 = true;
    }
    else
    {
        _S79 = (camera_0.shadow_bias_0.w) == 0.0f;
    }
    if(_S79)
    {
        _S79 = true;
    }
    else
    {
        _S79 = (camera_0.shadow_bias_0.w) >= 16.0f;
    }
    if(_S79)
    {
        return;
    }
    var dims_2 : vec2<u32>;
    var _S80 : u32 = dims_2[i32(0)];
    var _S81 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((irradiance_image_0));((_S80)) = dim.x;((_S81)) = dim.y;};
    dims_2[i32(0)] = _S80;
    dims_2[i32(1)] = _S81;
    var last_0 : u32 = dims_2.x * dims_2.y - u32(1);
    var header_0 : vec4<f32> = probe_load_0(u32(0), dims_2);
    if(slot_0 > (probe_index_0(header_0.x, last_0 / u32(2))))
    {
        return;
    }
    var keys_1 : u32 = clamp(probe_index_0(header_0.y, u32(16)), u32(1), u32(16));
    var start_1 : u32 = probe_index_0(header_0.z, last_0);
    var _S82 : u32 = u32(2) * slot_0;
    var rect_0 : vec4<f32> = probe_load_0(_S82 - u32(1), dims_2);
    var blend_0 : f32;
    if(front_0)
    {
        blend_0 = rect_0.x;
    }
    else
    {
        blend_0 = rect_0.z;
    }
    var origin_0 : u32 = probe_index_0(blend_0, last_0);
    if(front_0)
    {
        blend_0 = rect_0.y;
    }
    else
    {
        blend_0 = rect_0.w;
    }
    var pitch_0 : u32 = probe_index_0(blend_0, u32(2048));
    var _S83 : vec4<f32> = probe_load_0(_S82, dims_2);
    var coord_0 : vec2<f32> = saturate(uv_0) * clamp(_S83.xy, vec2<f32>(1.0f), vec2<f32>(2048.0f)) - vec2<f32>(0.5f);
    var _S84 : vec2<i32> = vec2<i32>(floor(coord_0));
    var i_0 : u32 = u32(i32(origin_0) + _S84.x + _S84.y * i32(pitch_0));
    if((camera_0.shadow_bias_0.w) < 0.0f)
    {
        blend_0 = saturate(-1.0f - camera_0.shadow_bias_0.w);
    }
    else
    {
        blend_0 = baked_blend_0();
    }
    var phase_1 : f32 = blend_0 * f32(keys_1 - u32(1));
    var p00_0 : vec4<f32> = surface_texel_0(i_0, dims_2, keys_1, phase_1, start_1);
    var p10_0 : vec4<f32> = surface_texel_0(i_0 + u32(1), dims_2, keys_1, phase_1, start_1);
    var _S85 : u32 = i_0 + pitch_0;
    var p01_0 : vec4<f32> = surface_texel_0(_S85, dims_2, keys_1, phase_1, start_1);
    var p11_0 : vec4<f32> = surface_texel_0(_S85 + u32(1), dims_2, keys_1, phase_1, start_1);
    var t_2 : vec2<f32> = fract(coord_0);
    var _S86 : vec3<f32> = vec3<f32>(t_2.x);
    var irradiance_0 : vec3<f32> = mix(mix(p00_0.xyz, p10_0.xyz, _S86), mix(p01_0.xyz, p11_0.xyz, _S86), vec3<f32>(t_2.y));
    var _S87 : f32 = header_0.w;
    if(_S87 == 2.0f)
    {
        _S79 = true;
    }
    else
    {
        _S79 = _S87 == 3.0f;
    }
    var view_0 : vec3<f32>;
    if(_S79)
    {
        var _S88 : vec4<u32> = vec4<u32>(clamp(vec4<f32>(p00_0.w, p10_0.w, p01_0.w, p11_0.w), vec4<f32>(0.0f), vec4<f32>(1.6777215e+07f)));
        if((camera_0.light_color_0.w) > 0.0f)
        {
            view_0 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
        }
        else
        {
            view_0 = camera_0.eye_0.xyz - position_2;
        }
        (*s_0).sky_visibility_0 = filtered_sky_visibility_0(_S88, t_2, reflect((vec3<f32>(0) - unit_or_0(view_0, (*s_0).normal_0)), (*s_0).normal_0), (*s_0).geometric_normal_0, (*s_0).roughness_0);
    }
    var _S89 : f32 = resolve_visibility_0(position_2, (*s_0).geometric_normal_0, pixel_2, depth_slope_0);
    var irradiance_1 : vec3<f32> = irradiance_0 * vec3<f32>(_S89);
    if((material_0.metallic_roughness_occlusion_cutoff_0.z) == 0.0f)
    {
        _S79 = (all(((material_0.emissive_normal_scale_0.xyz) == vec3<f32>(0.0f))));
    }
    else
    {
        _S79 = false;
    }
    if(_S79)
    {
        if(_S87 == 1.0f)
        {
            _S79 = true;
        }
        else
        {
            _S79 = _S87 == 3.0f;
        }
    }
    else
    {
        _S79 = false;
    }
    if(_S79)
    {
        _S79 = _S78 == u32(0);
    }
    else
    {
        _S79 = false;
    }
    if(_S79)
    {
        _S79 = (abs(camera_0.environment_0.w)) >= 2.0f;
    }
    else
    {
        _S79 = false;
    }
    if(_S79)
    {
        _S79 = ((*s_0).roughness_0) > 0.25f;
    }
    else
    {
        _S79 = false;
    }
    (*s_0).lightmapped_reflection_0 = _S79;
    if(_S79)
    {
        (*s_0).emissive_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
    }
    else
    {
        if(_S78 == u32(0))
        {
            (*s_0).emissive_0 = (*s_0).emissive_0 + irradiance_1 * (*s_0).base_color_0 * vec3<f32>((1.0f - (*s_0).metallic_0)) * vec3<f32>((*s_0).occlusion_0) / vec3<f32>(3.14159274101257324f);
        }
        else
        {
            if(_S78 == u32(1))
            {
                view_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
            }
            else
            {
                view_0 = vec3<f32>(0.89999997615814209f, 0.30000001192092896f, 0.03999999910593033f);
            }
            (*s_0).emissive_0 = view_0;
        }
    }
    (*s_0).occlusion_0 = 0.0f;
    return;
}

fn apply_lod_coverage_0( flags_1 : u32,  position_3 : vec2<f32>)
{
    var transition_0 : u32 = (flags_1 >> (u32(1)));
    if(transition_0 != u32(0))
    {
        if(((fract(52.98199844360351562f * fract(dot(floor(position_3), vec2<f32>(0.06711000204086304f, 0.00584000023081899f))))) < (f32((transition_0 & (u32(255)))) / 255.0f)) == (((transition_0 & (u32(256)))) != u32(0)))
        {
            discard;
        }
    }
    return;
}

fn oct_encode_0( direction_1 : vec3<f32>) -> vec2<f32>
{
    var _S90 : f32 = direction_1.z;
    var oct_1 : vec2<f32> = direction_1.xy / vec2<f32>(max(abs(direction_1.x) + abs(direction_1.y) + abs(_S90), 9.99999968265522539e-21f));
    var _S91 : vec2<f32>;
    if(_S90 >= 0.0f)
    {
        _S91 = oct_1;
    }
    else
    {
        _S91 = oct_wrap_0(oct_1);
    }
    return _S91;
}

fn isnan_1( x_3 : vec2<f32>) -> vec2<bool>
{
    var result_1 : vec2<bool>;
    var i_1 : i32 = i32(0);
    for(;;)
    {
        if(i_1 < i32(2))
        {
        }
        else
        {
            break;
        }
        result_1[i_1] = isnan_0(x_3[i_1]);
        i_1 = i_1 + i32(1);
    }
    return result_1;
}

fn pack_geometric_normal_0( direction_2 : vec3<f32>) -> f32
{
    var _S92 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_1 : vec2<f32> = oct_encode_0(direction_2) * _S92 + _S92;
    var encoded_2 : vec2<f32>;
    if((any((isnan_1(encoded_1)))))
    {
        encoded_2 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_2 = encoded_1;
    }
    var _S93 : vec2<u32> = vec2<u32>(round(clamp(encoded_2, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S93.x + (((_S93.y) << (u32(7)))))).x);
}

fn scene_gain_0( projection_gain_0 : f32) -> f32
{
    var _S94 : f32;
    if(projection_gain_0 == 0.0f)
    {
        _S94 = 1.0f;
    }
    else
    {
        _S94 = abs(projection_gain_0);
    }
    return _S94;
}

struct GBuffer_0
{
    @location(0) base_metallic_0 : vec4<f32>,
    @location(1) normal_roughness_0 : vec4<f32>,
    @location(2) emissive_occlusion_0 : vec4<f32>,
    @location(3) diffuse_parameters_0 : vec4<f32>,
};

struct pixelInput_0
{
    @location(0) world_position_0 : vec3<f32>,
    @location(1) world_normal_1 : vec3<f32>,
    @location(2) world_tangent_1 : vec4<f32>,
    @location(3) texcoord_1 : vec2<f32>,
    @interpolate(flat) @location(4) mirrored_0 : u32,
    @location(5) lightmap_uv_0 : vec2<f32>,
    @interpolate(flat) @location(6) lightmap_slot_0 : u32,
};

struct PixelInput_0
{
     world_position_1 : vec3<f32>,
     world_normal_2 : vec3<f32>,
     world_tangent_2 : vec4<f32>,
     texcoord_2 : vec2<f32>,
    mirrored_1 : u32,
     lightmap_uv_1 : vec2<f32>,
    lightmap_slot_1 : u32,
     pixel_3 : vec4<f32>,
     front_facing_1 : bool,
};

@fragment
fn main( _S95 : pixelInput_0, @builtin(position) pixel_4 : vec4<f32>, @builtin(front_facing) front_facing_2 : bool) -> GBuffer_0
{
    var _S96 : PixelInput_0;
    _S96.world_position_1 = _S95.world_position_0;
    _S96.world_normal_2 = _S95.world_normal_1;
    _S96.world_tangent_2 = _S95.world_tangent_1;
    _S96.texcoord_2 = _S95.texcoord_1;
    _S96.mirrored_1 = _S95.mirrored_0;
    _S96.lightmap_uv_1 = _S95.lightmap_uv_0;
    _S96.lightmap_slot_1 = _S95.lightmap_slot_0;
    _S96.pixel_3 = pixel_4;
    _S96.front_facing_1 = front_facing_2;
    var depth_slope_1 : vec2<f32> = vec2<f32>(dpdx(_S96.pixel_3.z), dpdy(_S96.pixel_3.z));
    var _S97 : bool = (_S96.front_facing_1) != ((((_S96.mirrored_1) & (u32(1)))) != u32(0));
    _S96.front_facing_1 = _S97;
    var _S98 : MaterialSample_0 = sample_material_0(_S96.world_normal_2, _S96.world_tangent_2, _S96.texcoord_2, _S97);
    var surface_1 : Surface_0 = _S98.surface_0;
    apply_lightmap_0(&(surface_1), _S96.lightmap_slot_1, _S97, _S96.lightmap_uv_1, _S96.world_position_1, _S96.pixel_3.xyz, depth_slope_1);
    apply_lod_coverage_0(_S96.mirrored_1, _S96.pixel_3.xy);
    var result_2 : GBuffer_0;
    result_2.base_metallic_0 = vec4<f32>(surface_1.base_color_0, surface_1.metallic_0);
    result_2.normal_roughness_0 = vec4<f32>(oct_encode_0(surface_1.normal_0), surface_1.roughness_0, pack_geometric_normal_0(surface_1.geometric_normal_0));
    result_2.emissive_occlusion_0 = vec4<f32>(min(surface_1.emissive_0 * vec3<f32>(scene_gain_0(camera_0.light_color_0.w)), vec3<f32>(65504.0f)), surface_1.occlusion_0);
    var r_0 : u32 = u32(round(saturate(surface_1.diffuse_roughness_0) * 65535.0f));
    var _S99 : u32;
    if(surface_1.lightmapped_reflection_0)
    {
        _S99 = u32(128);
    }
    else
    {
        _S99 = u32(0);
    }
    result_2.diffuse_parameters_0 = vec4<f32>(f32(surface_1.diffuse_model_0), f32((r_0 & (u32(255)))), f32((r_0 >> (u32(8)))), f32(_S99 + u32(round((1.0f - surface_1.sky_visibility_0) * 127.0f)))) / vec4<f32>(255.0f);
    return result_2;
}
