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

@binding(6) @group(2) var surface_aux_0 : texture_2d<f32>;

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
    var dx_0 : vec2<f32> = dpdx(texcoord_0);
    var dy_0 : vec2<f32> = dpdy(texcoord_0);
    var _S5 : bool;
    if(!front_facing_0)
    {
        _S5 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S5 = false;
    }
    if(_S5)
    {
        discard;
    }
    var base_0 : vec4<f32> = material_0.base_factor_0 * (textureSampleGrad((base_image_0), (material_sampler_0), (texcoord_0), (dx_0), (dy_0)));
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S5 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S5 = false;
    }
    if(_S5)
    {
        _S5 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S5 = alpha_0 <= 0.0f;
        }
        else
        {
            _S5 = false;
        }
    }
    if(_S5)
    {
        discard;
    }
    var result_0 : MaterialSample_0;
    result_0.surface_0.base_color_0 = base_0.xyz;
    var _S6 : f32;
    if(alpha_mode_0 == u32(2))
    {
        _S6 = alpha_0;
    }
    else
    {
        _S6 = 1.0f;
    }
    result_0.output_alpha_0 = _S6;
    var orm_0 : vec3<f32> = (textureSampleGrad((orm_image_0), (orm_sampler_0), (texcoord_0), (dx_0), (dy_0))).xyz;
    result_0.surface_0.metallic_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.x * orm_0.z, 0.0f, 1.0f);
    result_0.surface_0.roughness_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.y * orm_0.y, 0.0f, 1.0f);
    result_0.surface_0.diffuse_model_0 = ((material_0.flags_0.w) & (u32(3)));
    if((((material_0.flags_0.w) & (u32(4)))) != u32(0))
    {
        _S6 = f32(((material_0.flags_0.w) >> (u32(8)))) / 65535.0f;
    }
    else
    {
        _S6 = result_0.surface_0.roughness_0;
    }
    result_0.surface_0.diffuse_roughness_0 = _S6;
    result_0.surface_0.occlusion_0 = mix(1.0f, orm_0.x, clamp(material_0.metallic_roughness_occlusion_cutoff_0.z, 0.0f, 1.0f));
    const _S7 : vec3<f32> = vec3<f32>(0.0f, 0.0f, 1.0f);
    var n_0 : vec3<f32> = unit_or_0(world_normal_0, _S7);
    var _S8 : vec3<f32>;
    if(front_facing_0)
    {
        _S8 = n_0;
    }
    else
    {
        _S8 = (vec3<f32>(0) - n_0);
    }
    result_0.surface_0.geometric_normal_0 = _S8;
    var _S9 : vec3<f32> = world_tangent_0.xyz;
    var _S10 : vec3<f32> = _S9 - n_0 * vec3<f32>(dot(n_0, _S9));
    if((abs(n_0.z)) < 0.89999997615814209f)
    {
        _S8 = unit_or_0(cross(_S7, n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    else
    {
        _S8 = unit_or_0(cross(vec3<f32>(0.0f, 1.0f, 0.0f), n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    var t_0 : vec3<f32> = unit_or_0(_S10, _S8);
    var _S11 : vec3<f32> = cross(n_0, t_0);
    if((world_tangent_0.w) < 0.0f)
    {
        _S6 = -1.0f;
    }
    else
    {
        _S6 = 1.0f;
    }
    var b_0 : vec3<f32> = _S11 * vec3<f32>(_S6);
    var mapped_0 : vec3<f32> = (textureSampleGrad((normal_image_0), (normal_sampler_0), (texcoord_0), (dx_0), (dy_0))).xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f);
    if((material_0.flags_0.z) != u32(0))
    {
        if((material_0.flags_0.z) == u32(2))
        {
            mapped_0[i32(1)] = - mapped_0.y;
        }
        mapped_0[i32(2)] = sqrt(saturate(1.0f - dot(mapped_0.xy, mapped_0.xy)));
    }
    var _S12 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.emissive_normal_scale_0.w);
    mapped_0.x = _S12.x;
    mapped_0.y = _S12.y;
    var n_1 : vec3<f32> = unit_or_0(t_0 * vec3<f32>(mapped_0.x) + b_0 * vec3<f32>(mapped_0.y) + n_0 * vec3<f32>(mapped_0.z), n_0);
    if(front_facing_0)
    {
        _S8 = n_1;
    }
    else
    {
        _S8 = (vec3<f32>(0) - n_1);
    }
    result_0.surface_0.normal_0 = _S8;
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

fn surface_word_0( index_0 : u32) -> u32
{
    var width_0 : u32;
    var height_0 : u32;
    {var dim = textureDimensions((surface_aux_0));((width_0)) = dim.x;((height_0)) = dim.y;};
    var _S13 : u32 = min(index_0, width_0 * height_0 - u32(1));
    var _S14 : u32 = _S13 % width_0;
    var _S15 : i32 = i32(_S14);
    var _S16 : u32 = _S13 / width_0;
    var _S17 : vec3<i32> = vec3<i32>(_S15, i32(_S16), i32(0));
    var _S18 : vec4<u32> = vec4<u32>(round(saturate((textureLoad((surface_aux_0), ((_S17)).xy, ((_S17)).z))) * vec4<f32>(255.0f)));
    return ((((((_S18.x) | ((((_S18.y) << (u32(8))))))) | ((((_S18.z) << (u32(16))))))) | ((((_S18.w) << (u32(24))))));
}

fn surface_table_0( texel_0 : u32,  dims_0 : vec2<u32>) -> vec4<f32>
{
    var i_0 : u32 = u32(4) * texel_0;
    var _S19 : u32 = surface_word_0(i_0);
    var _S20 : f32 = f32(_S19);
    var _S21 : u32 = surface_word_0(i_0 + u32(1));
    var _S22 : f32 = f32(_S21);
    var _S23 : u32 = surface_word_0(i_0 + u32(2));
    var _S24 : f32 = f32(_S23);
    var _S25 : u32 = surface_word_0(i_0 + u32(3));
    return vec4<f32>(_S20, _S22, _S24, f32(_S25));
}

fn probe_index_0( value_1 : f32,  maximum_0 : u32) -> u32
{
    var _S26 : f32;
    if(value_1 >= 0.0f)
    {
        _S26 = min(value_1, f32(maximum_0));
    }
    else
    {
        _S26 = 0.0f;
    }
    return u32(_S26);
}

fn baked_blend_0() -> f32
{
    return saturate(camera_0.shadow_bias_0.w - 1.0f - 2.0f * f32(baked_debug_0()));
}

fn probe_load_0( index_1 : u32,  dims_1 : vec2<u32>) -> vec4<f32>
{
    var _S27 : u32 = dims_1.x;
    var _S28 : u32 = min(index_1, _S27 * dims_1.y - u32(1));
    var _S29 : u32 = _S28 % _S27;
    var _S30 : i32 = i32(_S29);
    var _S31 : u32 = _S28 / _S27;
    var _S32 : vec3<i32> = vec3<i32>(_S30, i32(_S31), i32(0));
    return (textureLoad((irradiance_image_0), ((_S32)).xy, ((_S32)).z));
}

fn surface_sky_mask_0( at_0 : u32,  dims_2 : vec2<u32>,  header_0 : u32) -> u32
{
    var _S33 : u32 = dims_2.x;
    var _S34 : u32 = min(at_0, _S33 * dims_2.y - u32(1));
    var _S35 : u32 = _S34 % _S33;
    var _S36 : u32 = _S34 / _S33;
    var descriptor_0 : u32 = surface_word_0(u32(4) * header_0 + (((_S36 >> (u32(3)))) * (((_S33 + u32(7)) >> (u32(3)))) + ((_S35 >> (u32(3))))));
    var bits_0 : u32 = (descriptor_0 >> (u32(28)));
    if(bits_0 == u32(15))
    {
        return (descriptor_0 & (u32(16777215)));
    }
    var body_0 : u32 = (descriptor_0 & (u32(268435455)));
    var local_0 : u32 = ((_S36 & (u32(7)))) * u32(8) + ((_S35 & (u32(7))));
    if(bits_0 == u32(0))
    {
        var bit_0 : u32 = u32(24) * local_0;
        var first_0 : u32 = body_0 + bit_0 / u32(32);
        var shift_0 : u32 = bit_0 % u32(32);
        var _S37 : u32 = surface_word_0(first_0);
        var mask_0 : u32 = (_S37 >> (shift_0));
        var mask_1 : u32;
        if(shift_0 > u32(8))
        {
            var _S38 : u32 = surface_word_0(first_0 + u32(1));
            mask_1 = (mask_0 | (((_S38 << ((u32(32) - shift_0))))));
        }
        else
        {
            mask_1 = mask_0;
        }
        return (mask_1 & (u32(16777215)));
    }
    var _S39 : bool;
    if(bits_0 != u32(1))
    {
        _S39 = bits_0 != u32(2);
    }
    else
    {
        _S39 = false;
    }
    if(_S39)
    {
        _S39 = bits_0 != u32(4);
    }
    else
    {
        _S39 = false;
    }
    if(_S39)
    {
        return u32(0);
    }
    var colors_0 : u32 = (u32(1) << (bits_0));
    var bit_1 : u32 = bits_0 * local_0;
    var indices_0 : u32 = surface_word_0(body_0 + colors_0 + bit_1 / u32(32));
    var _S40 : u32 = surface_word_0(body_0 + ((((indices_0 >> ((bit_1 % u32(32))))) & ((colors_0 - u32(1))))));
    return (_S40 & (u32(16777215)));
}

fn surface_texel_0( index_2 : u32,  dims_3 : vec2<u32>,  keys_0 : u32,  phase_0 : f32,  start_0 : u32) -> vec4<f32>
{
    var at_1 : u32 = start_0 + index_2 * keys_0 + u32(phase_0);
    var _S41 : vec4<f32> = probe_load_0(at_1, dims_3);
    var value_2 : vec4<f32> = _S41;
    var _S42 : f32 = fract(phase_0);
    if(_S42 > 0.0f)
    {
        var _S43 : vec3<f32> = value_2.xyz;
        var _S44 : vec4<f32> = probe_load_0(at_1 + u32(1), dims_3);
        var _S45 : vec3<f32> = mix(_S43, _S44.xyz, vec3<f32>(_S42));
        value_2.x = _S45.x;
        value_2.y = _S45.y;
        value_2.z = _S45.z;
    }
    var _S46 : u32 = surface_sky_mask_0(at_1, dims_3, start_0);
    value_2[i32(3)] = f32(_S46);
    return value_2;
}

fn filtered_sky_visibility_0( masks_0 : vec4<u32>,  t_1 : vec2<f32>,  reflected_0 : vec3<f32>,  normal_1 : vec3<f32>,  roughness_1 : f32) -> f32
{
    if((all((masks_0 == vec4<u32>(u32(0))))))
    {
        return 0.0f;
    }
    var _S47 : vec4<f32> = vec4<f32>(0.0f);
    var _S48 : f32 = roughness_1 * roughness_1;
    var _S49 : f32 = mix(32.0f, 1.0f, _S48);
    var _S50 : vec3<f32> = unit_or_0(mix(reflected_0, normal_1, vec3<f32>(_S48)), normal_1);
    var bit_2 : u32 = u32(0);
    var visible_0 : vec4<f32> = _S47;
    var total_0 : f32 = 0.0f;
    for(;;)
    {
        if(bit_2 < u32(24))
        {
        }
        else
        {
            break;
        }
        var _S51 : f32;
        if(((bit_2 & (u32(4)))) == u32(0))
        {
            _S51 = 1.0f;
        }
        else
        {
            _S51 = -1.0f;
        }
        var _S52 : f32;
        if(((bit_2 & (u32(2)))) == u32(0))
        {
            _S52 = 0.5f;
        }
        else
        {
            _S52 = -0.5f;
        }
        var _S53 : f32;
        if(((bit_2 & (u32(1)))) == u32(0))
        {
            _S53 = 0.5f;
        }
        else
        {
            _S53 = -0.5f;
        }
        var d_0 : vec3<f32> = vec3<f32>(_S51, _S52, _S53) * vec3<f32>(0.81649655103683472f);
        var d_1 : vec3<f32>;
        if(bit_2 < u32(8))
        {
            d_1 = d_0;
        }
        else
        {
            if(bit_2 < u32(16))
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
            w_0 = pow(saturate(dot(_S50, d_1)), _S49);
        }
        else
        {
            w_0 = 0.0f;
        }
        var visible_1 : vec4<f32> = visible_0 + vec4<f32>((((masks_0 >> (vec4<u32>(bit_2)))) & (vec4<u32>(u32(1))))) * vec4<f32>(w_0);
        var total_1 : f32 = total_0 + w_0;
        bit_2 = bit_2 + u32(1);
        visible_0 = visible_1;
        total_0 = total_1;
    }
    var _S54 : f32 = t_1.x;
    var _S55 : f32 = 1.0f - _S54;
    var _S56 : f32 = t_1.y;
    var _S57 : f32 = 1.0f - _S56;
    return saturate(dot(visible_0, vec4<f32>(_S55 * _S57, _S54 * _S57, _S55 * _S56, _S54 * _S56)) / max(total_0, 9.99999968265522539e-21f));
}

fn shadow_texel_0( at_2 : u32,  width_1 : u32) -> vec4<f32>
{
    var _S58 : u32 = at_2 % width_1;
    var _S59 : i32 = i32(_S58);
    var _S60 : u32 = at_2 / width_1;
    var _S61 : vec3<i32> = vec3<i32>(_S59, i32(_S60), i32(0));
    return (textureLoad((shadow_table_0), ((_S61)).xy, ((_S61)).z));
}

fn indirect_visibility_0( position_0 : vec3<f32>,  normal_2 : vec3<f32>,  pixel_0 : vec2<f32>) -> f32
{
    var width_2 : u32;
    var height_1 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_2)) = dim.x;((height_1)) = dim.y;};
    var texels_0 : u32 = width_2 * height_1;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S62 : vec4<f32> = shadow_texel_0(u32(0), width_2);
    var _S63 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S62.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S64 : vec4<f32> = shadow_texel_0(u32(1) + _S63.y * u32(16) + _S63.x, width_2);
    var range_0 : vec2<f32> = _S64.xy;
    var _S65 : u32 = texels_0 * u32(4);
    var _S66 : u32 = min(u32(range_0.x), _S65);
    var _S67 : u32 = min(u32(range_0.y), _S65 - _S66);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S67)
        {
        }
        else
        {
            break;
        }
        var word_0 : u32 = _S66 + j_0;
        var _S68 : vec4<f32> = shadow_texel_0(word_0 / u32(4), width_2);
        var _S69 : u32 = min(u32(_S68[word_0 % u32(4)]), texels_0 - u32(3));
        var a_0 : vec4<f32> = shadow_texel_0(_S69, width_2);
        var _S70 : vec4<f32> = shadow_texel_0(_S69 + u32(1), width_2);
        var _S71 : vec3<f32> = a_0.xyz;
        var segment_0 : vec3<f32> = _S70.xyz - _S71;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S69 + u32(2), width_2);
        var delta_0 : vec3<f32> = _S71 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S71, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S72 : f32 = a_0.w;
        var _S73 : bool;
        if(distance_0 >= (6.0f * _S72))
        {
            _S73 = true;
        }
        else
        {
            _S73 = (dot(delta_0, normal_2)) <= (- _S72);
        }
        if(_S73)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S74 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S74);
        var ratio_0 : f32 = saturate(_S72 / _S74);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S72)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_2)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn apply_lightmap_0( s_0 : ptr<function, Surface_0>,  slot_0 : u32,  front_0 : bool,  uv_0 : vec2<f32>,  position_1 : vec3<f32>,  pixel_1 : vec3<f32>)
{
    (*s_0).lightmapped_reflection_0 = false;
    (*s_0).sky_visibility_0 = 1.0f;
    var _S75 : u32 = baked_debug_0();
    if(_S75 > u32(0))
    {
        (*s_0).occlusion_0 = 1.0f;
        (*s_0).emissive_0 = vec3<f32>(0.0f);
    }
    var _S76 : bool;
    if(slot_0 == u32(0))
    {
        _S76 = true;
    }
    else
    {
        _S76 = (camera_0.shadow_bias_0.w) == 0.0f;
    }
    if(_S76)
    {
        _S76 = true;
    }
    else
    {
        _S76 = (camera_0.shadow_bias_0.w) >= 16.0f;
    }
    if(_S76)
    {
        return;
    }
    var dims_4 : vec2<u32>;
    var _S77 : u32 = dims_4[i32(0)];
    var _S78 : u32 = dims_4[i32(1)];
    {var dim = textureDimensions((irradiance_image_0));((_S77)) = dim.x;((_S78)) = dim.y;};
    dims_4[i32(0)] = _S77;
    dims_4[i32(1)] = _S78;
    var last_0 : u32 = dims_4.x * dims_4.y - u32(1);
    var _S79 : vec4<f32> = surface_table_0(u32(0), dims_4);
    var header_1 : vec4<f32> = _S79;
    if(slot_0 > (probe_index_0(_S79.x, last_0 / u32(2))))
    {
        return;
    }
    var keys_1 : u32 = clamp(probe_index_0(header_1.y, u32(16)), u32(1), u32(16));
    var start_1 : u32 = probe_index_0(header_1.z, last_0);
    var _S80 : u32 = u32(2) * slot_0;
    var rect_0 : vec4<f32> = surface_table_0(_S80 - u32(1), dims_4);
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
    var _S81 : vec4<f32> = surface_table_0(_S80, dims_4);
    var coord_0 : vec2<f32> = saturate(uv_0) * clamp(_S81.xy, vec2<f32>(1.0f), vec2<f32>(2048.0f)) - vec2<f32>(0.5f);
    var _S82 : vec2<i32> = vec2<i32>(floor(coord_0));
    var i_1 : u32 = u32(i32(origin_0) + _S82.x + _S82.y * i32(pitch_0));
    if((camera_0.shadow_bias_0.w) < 0.0f)
    {
        blend_0 = saturate(-1.0f - camera_0.shadow_bias_0.w);
    }
    else
    {
        blend_0 = baked_blend_0();
    }
    var phase_1 : f32 = blend_0 * f32(keys_1 - u32(1));
    var p00_0 : vec4<f32> = surface_texel_0(i_1, dims_4, keys_1, phase_1, start_1);
    var p10_0 : vec4<f32> = surface_texel_0(i_1 + u32(1), dims_4, keys_1, phase_1, start_1);
    var _S83 : u32 = i_1 + pitch_0;
    var p01_0 : vec4<f32> = surface_texel_0(_S83, dims_4, keys_1, phase_1, start_1);
    var p11_0 : vec4<f32> = surface_texel_0(_S83 + u32(1), dims_4, keys_1, phase_1, start_1);
    var t_2 : vec2<f32> = fract(coord_0);
    var _S84 : vec3<f32> = vec3<f32>(t_2.x);
    var flags_1 : u32 = u32(header_1.w);
    var irradiance_0 : vec3<f32> = mix(mix(p00_0.xyz, p10_0.xyz, _S84), mix(p01_0.xyz, p11_0.xyz, _S84), vec3<f32>(t_2.y)) * vec3<f32>((bitcast<f32>((((u32(127) + ((flags_1 >> (u32(2))))) << (u32(23)))))));
    header_1[i32(3)] = f32((flags_1 & (u32(3))));
    if((header_1.w) == 2.0f)
    {
        _S76 = true;
    }
    else
    {
        _S76 = (header_1.w) == 3.0f;
    }
    var view_0 : vec3<f32>;
    if(_S76)
    {
        var _S85 : vec4<u32> = vec4<u32>(clamp(vec4<f32>(p00_0.w, p10_0.w, p01_0.w, p11_0.w), vec4<f32>(0.0f), vec4<f32>(1.6777215e+07f)));
        if((camera_0.light_color_0.w) > 0.0f)
        {
            view_0 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
        }
        else
        {
            view_0 = camera_0.eye_0.xyz - position_1;
        }
        (*s_0).sky_visibility_0 = filtered_sky_visibility_0(_S85, t_2, reflect((vec3<f32>(0) - unit_or_0(view_0, (*s_0).normal_0)), (*s_0).normal_0), (*s_0).geometric_normal_0, (*s_0).roughness_0);
    }
    var _S86 : f32 = indirect_visibility_0(position_1, (*s_0).geometric_normal_0, pixel_1.xy);
    var irradiance_1 : vec3<f32> = irradiance_0 * vec3<f32>(_S86);
    if((material_0.metallic_roughness_occlusion_cutoff_0.z) == 0.0f)
    {
        _S76 = (all(((material_0.emissive_normal_scale_0.xyz) == vec3<f32>(0.0f))));
    }
    else
    {
        _S76 = false;
    }
    if(_S76)
    {
        if((header_1.w) == 1.0f)
        {
            _S76 = true;
        }
        else
        {
            _S76 = (header_1.w) == 3.0f;
        }
    }
    else
    {
        _S76 = false;
    }
    if(_S76)
    {
        _S76 = _S75 == u32(0);
    }
    else
    {
        _S76 = false;
    }
    if(_S76)
    {
        _S76 = (abs(camera_0.environment_0.w)) >= 2.0f;
    }
    else
    {
        _S76 = false;
    }
    if(_S76)
    {
        _S76 = ((*s_0).roughness_0) > 0.25f;
    }
    else
    {
        _S76 = false;
    }
    (*s_0).lightmapped_reflection_0 = _S76;
    if(_S76)
    {
        (*s_0).emissive_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
    }
    else
    {
        if(_S75 == u32(0))
        {
            (*s_0).emissive_0 = (*s_0).emissive_0 + irradiance_1 * (*s_0).base_color_0 * vec3<f32>((1.0f - (*s_0).metallic_0)) * vec3<f32>((*s_0).occlusion_0) / vec3<f32>(3.14159274101257324f);
        }
        else
        {
            if(_S75 == u32(1))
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

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S87 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S87 = 1.0f;
    }
    else
    {
        _S87 = -1.0f;
    }
    var _S88 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S88 = 1.0f;
    }
    else
    {
        _S88 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S87, _S88);
}

fn oct_encode_0( direction_0 : vec3<f32>) -> vec2<f32>
{
    var _S89 : f32 = direction_0.z;
    var oct_0 : vec2<f32> = direction_0.xy / vec2<f32>(max(abs(direction_0.x) + abs(direction_0.y) + abs(_S89), 9.99999968265522539e-21f));
    var _S90 : vec2<f32>;
    if(_S89 >= 0.0f)
    {
        _S90 = oct_0;
    }
    else
    {
        _S90 = oct_wrap_0(oct_0);
    }
    return _S90;
}

fn isnan_1( x_2 : vec2<f32>) -> vec2<bool>
{
    var result_1 : vec2<bool>;
    var i_2 : i32 = i32(0);
    for(;;)
    {
        if(i_2 < i32(2))
        {
        }
        else
        {
            break;
        }
        result_1[i_2] = isnan_0(x_2[i_2]);
        i_2 = i_2 + i32(1);
    }
    return result_1;
}

fn pack_geometric_normal_0( direction_1 : vec3<f32>) -> f32
{
    var _S91 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_0 : vec2<f32> = oct_encode_0(direction_1) * _S91 + _S91;
    var encoded_1 : vec2<f32>;
    if((any((isnan_1(encoded_0)))))
    {
        encoded_1 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_1 = encoded_0;
    }
    var _S92 : vec2<u32> = vec2<u32>(round(clamp(encoded_1, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S92.x + (((_S92.y) << (u32(7)))))).x);
}

fn scene_gain_0( projection_gain_0 : f32) -> f32
{
    var _S93 : f32;
    if(projection_gain_0 == 0.0f)
    {
        _S93 = 1.0f;
    }
    else
    {
        _S93 = abs(projection_gain_0);
    }
    return _S93;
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
    @location(5) lightmap_uv_0 : vec2<f32>,
    @interpolate(flat) @location(6) lightmap_slot_0 : u32,
};

@fragment
fn main( _S94 : pixelInput_0, @builtin(position) pixel_2 : vec4<f32>, @builtin(front_facing) front_facing_1 : bool) -> GBuffer_0
{
    var _S95 : MaterialSample_0 = sample_material_0(_S94.world_normal_1, _S94.world_tangent_1, _S94.texcoord_1, front_facing_1);
    var surface_1 : Surface_0 = _S95.surface_0;
    apply_lightmap_0(&(surface_1), _S94.lightmap_slot_0, front_facing_1, _S94.lightmap_uv_0, _S94.world_position_0, pixel_2.xyz);
    var result_2 : GBuffer_0;
    result_2.base_metallic_0 = vec4<f32>(surface_1.base_color_0, surface_1.metallic_0);
    result_2.normal_roughness_0 = vec4<f32>(oct_encode_0(surface_1.normal_0), surface_1.roughness_0, pack_geometric_normal_0(surface_1.geometric_normal_0));
    result_2.emissive_occlusion_0 = vec4<f32>(min(surface_1.emissive_0 * vec3<f32>(scene_gain_0(camera_0.light_color_0.w)), vec3<f32>(65504.0f)), surface_1.occlusion_0);
    var r_0 : u32 = u32(round(saturate(surface_1.diffuse_roughness_0) * 65535.0f));
    var _S96 : u32;
    if(surface_1.lightmapped_reflection_0)
    {
        _S96 = u32(128);
    }
    else
    {
        _S96 = u32(0);
    }
    result_2.diffuse_parameters_0 = vec4<f32>(f32(surface_1.diffuse_model_0), f32((r_0 & (u32(255)))), f32((r_0 >> (u32(8)))), f32(_S96 + u32(round((1.0f - surface_1.sky_visibility_0) * 127.0f)))) / vec4<f32>(255.0f);
    return result_2;
}
