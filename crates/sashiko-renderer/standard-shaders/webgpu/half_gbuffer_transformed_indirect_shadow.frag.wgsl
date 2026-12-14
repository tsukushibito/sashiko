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

@binding(3) @group(1) var emissive_image_0 : texture_2d<f32>;

@binding(7) @group(1) var emissive_sampler_0 : sampler;

@binding(2) @group(1) var orm_image_0 : texture_2d<f32>;

@binding(6) @group(1) var orm_sampler_0 : sampler;

@binding(1) @group(1) var normal_image_0 : texture_2d<f32>;

@binding(5) @group(1) var normal_sampler_0 : sampler;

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

fn rcp_0( x_1 : f32) -> f32
{
    return 1.0f / x_1;
}

fn sample_terrain_0( uv_0 : vec2<f32>,  dx_0 : vec2<f32>,  dy_0 : vec2<f32>,  albedo_0 : ptr<function, vec3<f32>>,  normal_0 : ptr<function, vec3<f32>>,  roughness_0 : ptr<function, f32>)
{
    var local_0 : vec2<f32> = uv_0 * material_0.base_factor_0.xy + material_0.base_factor_0.zw;
    var edge_0 : vec2<f32> = min(local_0, vec2<f32>(1.0f) - local_0) - material_0.metallic_roughness_occlusion_cutoff_0.xx;
    var footprint_0 : vec2<f32> = max(abs(dx_0), abs(dy_0)) * material_0.base_factor_0.xy;
    const _S4 : vec2<f32> = vec2<f32>(1.0f, 0.5f);
    var a_0 : vec2<f32> = local_0 * _S4;
    var b_0 : vec2<f32> = (uv_0 * material_0.emissive_normal_scale_0.xy + material_0.emissive_normal_scale_0.zw) * _S4;
    var _S5 : vec4<f32> = vec4<f32>((saturate(min(edge_0.x, edge_0.y) * 48.0f) * saturate(2.0f - max(footprint_0.x, footprint_0.y) * material_0.metallic_roughness_occlusion_cutoff_0.z)));
    var low_0 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0), (0.0f))), _S5);
    if((material_0.flags_0.z) == u32(4))
    {
        (*albedo_0) = low_0.xyz;
        (*normal_0) = vec3<f32>(0.0f, 0.0f, 1.0f);
        (*roughness_0) = 1.0f;
        return;
    }
    const next_0 : vec2<f32> = vec2<f32>(0.0f, 0.5f);
    var _S6 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0 + next_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0 + next_0), (0.0f))), _S5);
    const tile_0 : vec2<f32> = vec2<f32>(0.25f, 0.5f);
    var scale_0 : vec2<f32> = tile_0 * vec2<f32>(0.9375f);
    var _S7 : vec2<f32> = fract(uv_0) * scale_0 + tile_0 * vec2<f32>(0.03125f);
    var _S8 : vec3<f32> = vec3<f32>(0.0f);
    (*albedo_0) = _S8;
    (*normal_0) = _S8;
    (*roughness_0) = 0.0f;
    var i_0 : u32 = u32(0);
    var total_0 : f32 = 0.0f;
    for(;;)
    {
        if(i_0 < u32(8))
        {
        }
        else
        {
            break;
        }
        var w_0 : f32;
        if(i_0 < u32(4))
        {
            w_0 = low_0[(i_0 & (u32(3)))];
        }
        else
        {
            w_0 = _S6[(i_0 & (u32(3)))];
        }
        if(w_0 > 0.0f)
        {
            var coord_0 : vec2<f32> = _S7 + vec2<f32>(f32((i_0 & (u32(3)))), f32((i_0 >> (u32(2))))) * tile_0;
            var _S9 : vec2<f32> = dx_0 * scale_0;
            var _S10 : vec2<f32> = dy_0 * scale_0;
            var packed_0 : vec4<f32> = (textureSampleGrad((normal_image_0), (normal_sampler_0), (coord_0), (_S9), (_S10)));
            (*albedo_0) = (*albedo_0) + vec3<f32>(w_0) * (textureSampleGrad((base_image_0), (material_sampler_0), (coord_0), (_S9), (_S10))).xyz;
            (*normal_0) = (*normal_0) + vec3<f32>(w_0) * (packed_0.xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f));
            (*roughness_0) = (*roughness_0) + w_0 * packed_0.w;
            total_0 = total_0 + w_0;
        }
        i_0 = i_0 + u32(1);
    }
    var inv_0 : f32 = rcp_0(max(total_0, 0.00009999999747379f));
    var _S11 : vec3<f32> = vec3<f32>(inv_0);
    (*albedo_0) = (*albedo_0) * _S11;
    (*normal_0) = (*normal_0) * _S11;
    (*roughness_0) = saturate((*roughness_0) * inv_0);
    return;
}

fn max_direction_magnitude_0( value_0 : vec3<f32>) -> u32
{
    var magnitude_0 : vec3<u32> = ((bitcast<vec3<u32>>((value_0))) & (vec3<u32>(u32(2147483647))));
    return max(max(magnitude_0.x, magnitude_0.y), magnitude_0.z);
}

fn extreme_direction_shift_0( magnitude_1 : u32) -> i32
{
    var _S12 : bool;
    if(magnitude_1 == u32(0))
    {
        _S12 = true;
    }
    else
    {
        _S12 = magnitude_1 >= u32(2139095040);
    }
    if(_S12)
    {
        _S12 = true;
    }
    else
    {
        if(magnitude_1 >= (bitcast<u32>((9.99999993922529029e-09f))))
        {
            _S12 = magnitude_1 <= (bitcast<u32>((1.0e+08f)));
        }
        else
        {
            _S12 = false;
        }
    }
    if(_S12)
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
    var _S13 : vec3<f32>;
    if(shift_1 == i32(0))
    {
        _S13 = value_2;
    }
    else
    {
        _S13 = shift_direction_0(value_2, shift_1);
    }
    return _S13;
}

fn rsqrt_0( x_2 : f32) -> f32
{
    return 1.0f / sqrt(x_2);
}

fn unit_or_0( value_3 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_3, value_3);
    var _S14 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S14 = value_3 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S14 = fallback_0;
    }
    return _S14;
}

struct Surface_0
{
     base_color_0 : vec3<f32>,
     normal_1 : vec3<f32>,
     geometric_normal_0 : vec3<f32>,
     emissive_0 : vec3<f32>,
     metallic_0 : f32,
     roughness_1 : f32,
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
    var _S15 : vec4<f32> = world_tangent_0;
    var dx_1 : vec2<f32> = dpdx(texcoord_0);
    var dy_1 : vec2<f32> = dpdy(texcoord_0);
    var _S16 : bool;
    if(!front_facing_0)
    {
        _S16 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S16 = false;
    }
    if(_S16)
    {
        discard;
    }
    var _S17 : vec4<f32> = vec4<f32>(1.0f);
    var base_0 : vec4<f32>;
    if((material_0.flags_0.z) < u32(3))
    {
        base_0 = material_0.base_factor_0 * (textureSampleGrad((base_image_0), (material_sampler_0), (texcoord_0), (dx_1), (dy_1)));
    }
    else
    {
        base_0 = _S17;
    }
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S16 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S16 = false;
    }
    if(_S16)
    {
        _S16 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S16 = alpha_0 <= 0.0f;
        }
        else
        {
            _S16 = false;
        }
    }
    if(_S16)
    {
        discard;
    }
    var result_0 : MaterialSample_0;
    var _S18 : f32;
    if(alpha_mode_0 == u32(2))
    {
        _S18 = alpha_0;
    }
    else
    {
        _S18 = 1.0f;
    }
    result_0.output_alpha_0 = _S18;
    var mapped_0 : vec3<f32>;
    if((material_0.flags_0.z) >= u32(3))
    {
        var _S19 : vec3<f32> = result_0.surface_0.base_color_0;
        var _S20 : f32 = result_0.surface_0.roughness_1;
        sample_terrain_0(texcoord_0, dx_1, dy_1, &(_S19), &(mapped_0), &(_S20));
        result_0.surface_0.base_color_0 = _S19;
        result_0.surface_0.roughness_1 = _S20;
        var _S21 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.metallic_roughness_occlusion_cutoff_0.y);
        mapped_0.x = _S21.x;
        mapped_0.y = _S21.y;
        result_0.surface_0.metallic_0 = 0.0f;
        result_0.surface_0.occlusion_0 = 1.0f;
        result_0.surface_0.emissive_0 = vec3<f32>(0.0f);
    }
    else
    {
        result_0.surface_0.base_color_0 = base_0.xyz;
        var orm_0 : vec3<f32> = (textureSampleGrad((orm_image_0), (orm_sampler_0), (texcoord_0), (dx_1), (dy_1))).xyz;
        result_0.surface_0.metallic_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.x * orm_0.z, 0.0f, 1.0f);
        result_0.surface_0.roughness_1 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.y * orm_0.y, 0.0f, 1.0f);
        result_0.surface_0.occlusion_0 = mix(1.0f, orm_0.x, clamp(material_0.metallic_roughness_occlusion_cutoff_0.z, 0.0f, 1.0f));
        mapped_0 = (textureSampleGrad((normal_image_0), (normal_sampler_0), (texcoord_0), (dx_1), (dy_1))).xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f);
        if((material_0.flags_0.z) != u32(0))
        {
            if((material_0.flags_0.z) == u32(2))
            {
                mapped_0[i32(1)] = - mapped_0.y;
            }
            mapped_0[i32(2)] = sqrt(saturate(1.0f - dot(mapped_0.xy, mapped_0.xy)));
        }
        var _S22 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.emissive_normal_scale_0.w);
        mapped_0.x = _S22.x;
        mapped_0.y = _S22.y;
        result_0.surface_0.emissive_0 = material_0.emissive_normal_scale_0.xyz * (textureSampleGrad((emissive_image_0), (emissive_sampler_0), (texcoord_0), (dx_1), (dy_1))).xyz;
    }
    result_0.surface_0.diffuse_model_0 = ((material_0.flags_0.w) & (u32(3)));
    if((((material_0.flags_0.w) & (u32(4)))) != u32(0))
    {
        _S18 = f32(((material_0.flags_0.w) >> (u32(8)))) / 65535.0f;
    }
    else
    {
        _S18 = result_0.surface_0.roughness_1;
    }
    result_0.surface_0.diffuse_roughness_0 = _S18;
    var _S23 : vec3<f32> = scale_extreme_direction_0(world_normal_0);
    var _S24 : vec3<f32> = scale_extreme_direction_0(_S15.xyz);
    _S15.x = _S24.x;
    _S15.y = _S24.y;
    _S15.z = _S24.z;
    const _S25 : vec3<f32> = vec3<f32>(0.0f, 0.0f, 1.0f);
    var n_0 : vec3<f32> = unit_or_0(_S23, _S25);
    var _S26 : vec3<f32>;
    if(front_facing_0)
    {
        _S26 = n_0;
    }
    else
    {
        _S26 = (vec3<f32>(0) - n_0);
    }
    result_0.surface_0.geometric_normal_0 = _S26;
    var _S27 : vec3<f32> = _S15.xyz - n_0 * vec3<f32>(dot(n_0, _S15.xyz));
    if((abs(n_0.z)) < 0.89999997615814209f)
    {
        _S26 = unit_or_0(cross(_S25, n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    else
    {
        _S26 = unit_or_0(cross(vec3<f32>(0.0f, 1.0f, 0.0f), n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    var t_0 : vec3<f32> = unit_or_0(_S27, _S26);
    var _S28 : vec3<f32> = cross(n_0, t_0);
    if((_S15.w) < 0.0f)
    {
        _S18 = -1.0f;
    }
    else
    {
        _S18 = 1.0f;
    }
    var n_1 : vec3<f32> = unit_or_0(t_0 * vec3<f32>(mapped_0.x) + _S28 * vec3<f32>(_S18) * vec3<f32>(mapped_0.y) + n_0 * vec3<f32>(mapped_0.z), n_0);
    if(front_facing_0)
    {
        _S26 = n_1;
    }
    else
    {
        _S26 = (vec3<f32>(0) - n_1);
    }
    result_0.surface_0.normal_1 = _S26;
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
    var _S29 : u32 = dims_0.x;
    var _S30 : u32 = min(index_0, _S29 * dims_0.y - u32(1));
    var _S31 : u32 = _S30 % _S29;
    var _S32 : i32 = i32(_S31);
    var _S33 : u32 = _S30 / _S29;
    var _S34 : vec3<i32> = vec3<i32>(_S32, i32(_S33), i32(0));
    return (textureLoad((irradiance_image_0), ((_S34)).xy, ((_S34)).z));
}

fn probe_index_0( value_4 : f32,  maximum_0 : u32) -> u32
{
    var _S35 : f32;
    if(value_4 >= 0.0f)
    {
        _S35 = min(value_4, f32(maximum_0));
    }
    else
    {
        _S35 = 0.0f;
    }
    return u32(_S35);
}

fn baked_blend_0() -> f32
{
    return saturate(camera_0.shadow_bias_0.w - 1.0f - 2.0f * f32(baked_debug_0()));
}

fn surface_texel_0( index_1 : u32,  dims_1 : vec2<u32>,  keys_0 : u32,  phase_0 : f32,  start_0 : u32) -> vec4<f32>
{
    var at_0 : u32 = start_0 + index_1 * keys_0 + u32(phase_0);
    var _S36 : vec4<f32> = probe_load_0(at_0, dims_1);
    var value_5 : vec4<f32> = _S36;
    var _S37 : f32 = fract(phase_0);
    if(_S37 > 0.0f)
    {
        var _S38 : vec3<f32> = value_5.xyz;
        var _S39 : vec4<f32> = probe_load_0(at_0 + u32(1), dims_1);
        var _S40 : vec3<f32> = mix(_S38, _S39.xyz, vec3<f32>(_S37));
        value_5.x = _S40.x;
        value_5.y = _S40.y;
        value_5.z = _S40.z;
    }
    return value_5;
}

fn filtered_sky_visibility_0( masks_0 : vec4<u32>,  t_1 : vec2<f32>,  reflected_0 : vec3<f32>,  normal_2 : vec3<f32>,  roughness_2 : f32) -> f32
{
    if((all((masks_0 == vec4<u32>(u32(0))))))
    {
        return 0.0f;
    }
    var _S41 : vec4<f32> = vec4<f32>(0.0f);
    var _S42 : f32 = roughness_2 * roughness_2;
    var _S43 : f32 = mix(32.0f, 1.0f, _S42);
    var _S44 : vec3<f32> = unit_or_0(mix(reflected_0, normal_2, vec3<f32>(_S42)), normal_2);
    var bit_0 : u32 = u32(0);
    var visible_0 : vec4<f32> = _S41;
    var total_1 : f32 = 0.0f;
    for(;;)
    {
        if(bit_0 < u32(24))
        {
        }
        else
        {
            break;
        }
        var _S45 : f32;
        if(((bit_0 & (u32(4)))) == u32(0))
        {
            _S45 = 1.0f;
        }
        else
        {
            _S45 = -1.0f;
        }
        var _S46 : f32;
        if(((bit_0 & (u32(2)))) == u32(0))
        {
            _S46 = 0.5f;
        }
        else
        {
            _S46 = -0.5f;
        }
        var _S47 : f32;
        if(((bit_0 & (u32(1)))) == u32(0))
        {
            _S47 = 0.5f;
        }
        else
        {
            _S47 = -0.5f;
        }
        var d_0 : vec3<f32> = vec3<f32>(_S45, _S46, _S47) * vec3<f32>(0.81649655103683472f);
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
        var w_1 : f32;
        if((dot(normal_2, d_1)) > 0.0f)
        {
            w_1 = pow(saturate(dot(_S44, d_1)), _S43);
        }
        else
        {
            w_1 = 0.0f;
        }
        var visible_1 : vec4<f32> = visible_0 + vec4<f32>((((masks_0 >> (vec4<u32>(bit_0)))) & (vec4<u32>(u32(1))))) * vec4<f32>(w_1);
        var total_2 : f32 = total_1 + w_1;
        bit_0 = bit_0 + u32(1);
        visible_0 = visible_1;
        total_1 = total_2;
    }
    var _S48 : f32 = t_1.x;
    var _S49 : f32 = 1.0f - _S48;
    var _S50 : f32 = t_1.y;
    var _S51 : f32 = 1.0f - _S50;
    return saturate(dot(visible_0, vec4<f32>(_S49 * _S51, _S48 * _S51, _S49 * _S50, _S48 * _S50)) / max(total_1, 9.99999968265522539e-21f));
}

fn shadow_texel_0( at_1 : u32,  width_0 : u32) -> vec4<f32>
{
    var _S52 : u32 = at_1 % width_0;
    var _S53 : i32 = i32(_S52);
    var _S54 : u32 = at_1 / width_0;
    var _S55 : vec3<i32> = vec3<i32>(_S53, i32(_S54), i32(0));
    return (textureLoad((shadow_table_0), ((_S55)).xy, ((_S55)).z));
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S56 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S56 = 1.0f;
    }
    else
    {
        _S56 = -1.0f;
    }
    var _S57 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S57 = 1.0f;
    }
    else
    {
        _S57 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S56, _S57);
}

fn oct_decode_0( oct_0 : vec2<f32>) -> vec3<f32>
{
    var _S58 : vec3<f32> = vec3<f32>(oct_0, 1.0f - abs(oct_0.x) - abs(oct_0.y));
    var direction_0 : vec3<f32> = _S58;
    if((_S58.z) < 0.0f)
    {
        var _S59 : vec2<f32> = oct_wrap_0(oct_0);
        direction_0.x = _S59.x;
        direction_0.y = _S59.y;
    }
    return unit_or_0(direction_0, vec3<f32>(0.0f, 0.0f, 1.0f));
}

fn unpack_geometric_normal_0( encoded_0 : f32) -> vec3<f32>
{
    var packed_1 : u32 = (((pack2x16float(vec2f((encoded_0),0.0))) - u32(1024)) & (u32(16383)));
    return oct_decode_0(vec2<f32>(f32((packed_1 & (u32(127)))), f32((packed_1 >> (u32(7))))) * vec2<f32>(0.015748031437397f) - vec2<f32>(1.0f));
}

fn indirect_visibility_0( position_0 : vec3<f32>,  normal_3 : vec3<f32>,  pixel_0 : vec2<f32>) -> f32
{
    var width_1 : u32;
    var height_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_1)) = dim.x;((height_0)) = dim.y;};
    var texels_0 : u32 = width_1 * height_0;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S60 : vec4<f32> = shadow_texel_0(u32(0), width_1);
    var _S61 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S60.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S62 : vec4<f32> = shadow_texel_0(u32(1) + _S61.y * u32(16) + _S61.x, width_1);
    var range_0 : vec2<f32> = _S62.xy;
    var _S63 : u32 = texels_0 * u32(4);
    var _S64 : u32 = min(u32(range_0.x), _S63);
    var _S65 : u32 = min(u32(range_0.y), _S63 - _S64);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S65)
        {
        }
        else
        {
            break;
        }
        var word_0 : u32 = _S64 + j_0;
        var _S66 : vec4<f32> = shadow_texel_0(word_0 / u32(4), width_1);
        var _S67 : u32 = min(u32(_S66[word_0 % u32(4)]), texels_0 - u32(3));
        var a_1 : vec4<f32> = shadow_texel_0(_S67, width_1);
        var _S68 : vec4<f32> = shadow_texel_0(_S67 + u32(1), width_1);
        var _S69 : vec3<f32> = a_1.xyz;
        var segment_0 : vec3<f32> = _S68.xyz - _S69;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S67 + u32(2), width_1);
        var delta_0 : vec3<f32> = _S69 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S69, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S70 : f32 = a_1.w;
        var _S71 : bool;
        if(distance_0 >= (6.0f * _S70))
        {
            _S71 = true;
        }
        else
        {
            _S71 = (dot(delta_0, normal_3)) <= (- _S70);
        }
        if(_S71)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S72 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S72);
        var ratio_0 : f32 = saturate(_S70 / _S72);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S70)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_3)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn resolve_visibility_0( position_1 : vec3<f32>,  normal_4 : vec3<f32>,  pixel_1 : vec3<f32>,  slope_0 : vec2<f32>) -> f32
{
    var w_2 : u32;
    var h_0 : u32;
    {var dim = textureDimensions((half_shadow_0));((w_2)) = dim.x;((h_0)) = dim.y;};
    var _S73 : vec2<f32> = vec2<f32>(f32(w_2), f32(h_0));
    var _S74 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var scale_1 : vec2<f32> = _S73 / _S74.zw;
    var _S75 : vec2<f32> = pixel_1.xy;
    var _S76 : vec2<f32> = vec2<f32>(0.5f);
    var _S77 : vec2<f32> = _S75 * scale_1 - _S76;
    var tw_0 : u32;
    var th_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((tw_0)) = dim.x;((th_0)) = dim.y;};
    var _S78 : vec4<f32> = shadow_texel_0(u32(0), tw_0);
    var _S79 : vec2<u32> = vec2<u32>(clamp(_S75 * _S78.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S80 : u32 = u32(1) + _S79.y * u32(16) + _S79.x;
    var _S81 : bool;
    if(_S80 >= (tw_0 * th_0))
    {
        _S81 = true;
    }
    else
    {
        var _S82 : vec4<f32> = shadow_texel_0(_S80, tw_0);
        _S81 = (_S82.y) == 0.0f;
    }
    if(_S81)
    {
        return 1.0f;
    }
    var lowest_0 : f32 = 1.0f;
    var highest_0 : f32 = 0.0f;
    var y_0 : i32 = i32(0);
    var visibility_0 : f32 = 0.0f;
    var total_3 : f32 = 0.0f;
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
        var x_3 : i32 = i32(0);
        var visibility_1 : f32 = visibility_0;
        var total_4 : f32 = total_3;
        for(;;)
        {
            if(x_3 < i32(2))
            {
            }
            else
            {
                break;
            }
            var texel_0 : vec2<i32> = clamp(vec2<i32>(floor(_S77)) + vec2<i32>(x_3, y_0), vec2<i32>(i32(0), i32(0)), vec2<i32>(i32(w_2 - u32(1)), i32(h_0 - u32(1))));
            var _S83 : vec3<i32> = vec3<i32>(texel_0, i32(0));
            var sample_0 : vec4<f32> = (textureLoad((half_shadow_0), ((_S83)).xy, ((_S83)).z));
            var z_0 : f32 = (sample_0.y + sample_0.z) / 1024.0f;
            var projected_0 : f32 = pixel_1.z + dot((vec2<f32>(texel_0) + _S76) / scale_1 - _S75, slope_0);
            var _S84 : f32 = sample_0.w;
            if(_S84 == 0.0f)
            {
                _S81 = true;
            }
            else
            {
                _S81 = (abs(z_0 - projected_0)) > 9.99999997475242708e-07f;
            }
            var _S85 : bool;
            if(_S81)
            {
                _S85 = true;
            }
            else
            {
                _S85 = (dot(normal_4, unpack_geometric_normal_0(_S84))) < 0.98000001907348633f;
            }
            if(_S85)
            {
                x_3 = x_3 + i32(1);
                continue;
            }
            var _S86 : vec2<f32> = fract(_S77);
            var weights_0 : vec2<f32> = mix(vec2<f32>(1.0f) - _S86, _S86, vec2<f32>(f32(x_3), f32(y_0)));
            var weight_0 : f32 = weights_0.x * weights_0.y;
            var _S87 : f32 = sample_0.x;
            var visibility_2 : f32 = visibility_1 + _S87 * weight_0;
            var total_5 : f32 = total_4 + weight_0;
            var _S88 : f32 = max(highest_1, _S87);
            lowest_1 = min(lowest_1, _S87);
            highest_1 = _S88;
            visibility_1 = visibility_2;
            total_4 = total_5;
            x_3 = x_3 + i32(1);
        }
        var y_1 : i32 = y_0 + i32(1);
        lowest_0 = lowest_1;
        highest_0 = highest_1;
        y_0 = y_1;
        visibility_0 = visibility_1;
        total_3 = total_4;
    }
    if(total_3 > 0.0f)
    {
        _S81 = (highest_0 - lowest_0) < 0.10000000149011612f;
    }
    else
    {
        _S81 = false;
    }
    if(_S81)
    {
        return visibility_0 / total_3;
    }
    var _S89 : f32 = indirect_visibility_0(position_1, normal_4, _S75);
    return _S89;
}

fn apply_lightmap_0( s_0 : ptr<function, Surface_0>,  slot_0 : u32,  front_0 : bool,  uv_1 : vec2<f32>,  position_2 : vec3<f32>,  pixel_2 : vec3<f32>,  depth_slope_0 : vec2<f32>)
{
    (*s_0).lightmapped_reflection_0 = false;
    (*s_0).sky_visibility_0 = 1.0f;
    var _S90 : u32 = baked_debug_0();
    if(_S90 > u32(0))
    {
        (*s_0).occlusion_0 = 1.0f;
        (*s_0).emissive_0 = vec3<f32>(0.0f);
    }
    var _S91 : bool;
    if(slot_0 == u32(0))
    {
        _S91 = true;
    }
    else
    {
        _S91 = (camera_0.shadow_bias_0.w) == 0.0f;
    }
    if(_S91)
    {
        _S91 = true;
    }
    else
    {
        _S91 = (camera_0.shadow_bias_0.w) >= 16.0f;
    }
    if(_S91)
    {
        return;
    }
    var dims_2 : vec2<u32>;
    var _S92 : u32 = dims_2[i32(0)];
    var _S93 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((irradiance_image_0));((_S92)) = dim.x;((_S93)) = dim.y;};
    dims_2[i32(0)] = _S92;
    dims_2[i32(1)] = _S93;
    var last_0 : u32 = dims_2.x * dims_2.y - u32(1);
    var header_0 : vec4<f32> = probe_load_0(u32(0), dims_2);
    if(slot_0 > (probe_index_0(header_0.x, last_0 / u32(2))))
    {
        return;
    }
    var keys_1 : u32 = clamp(probe_index_0(header_0.y, u32(16)), u32(1), u32(16));
    var start_1 : u32 = probe_index_0(header_0.z, last_0);
    var _S94 : u32 = u32(2) * slot_0;
    var rect_0 : vec4<f32> = probe_load_0(_S94 - u32(1), dims_2);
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
    var _S95 : vec4<f32> = probe_load_0(_S94, dims_2);
    var coord_1 : vec2<f32> = saturate(uv_1) * clamp(_S95.xy, vec2<f32>(1.0f), vec2<f32>(2048.0f)) - vec2<f32>(0.5f);
    var _S96 : vec2<i32> = vec2<i32>(floor(coord_1));
    var i_1 : u32 = u32(i32(origin_0) + _S96.x + _S96.y * i32(pitch_0));
    if((camera_0.shadow_bias_0.w) < 0.0f)
    {
        blend_0 = saturate(-1.0f - camera_0.shadow_bias_0.w);
    }
    else
    {
        blend_0 = baked_blend_0();
    }
    var phase_1 : f32 = blend_0 * f32(keys_1 - u32(1));
    var p00_0 : vec4<f32> = surface_texel_0(i_1, dims_2, keys_1, phase_1, start_1);
    var p10_0 : vec4<f32> = surface_texel_0(i_1 + u32(1), dims_2, keys_1, phase_1, start_1);
    var _S97 : u32 = i_1 + pitch_0;
    var p01_0 : vec4<f32> = surface_texel_0(_S97, dims_2, keys_1, phase_1, start_1);
    var p11_0 : vec4<f32> = surface_texel_0(_S97 + u32(1), dims_2, keys_1, phase_1, start_1);
    var t_2 : vec2<f32> = fract(coord_1);
    var _S98 : vec3<f32> = vec3<f32>(t_2.x);
    var irradiance_0 : vec3<f32> = mix(mix(p00_0.xyz, p10_0.xyz, _S98), mix(p01_0.xyz, p11_0.xyz, _S98), vec3<f32>(t_2.y));
    var _S99 : f32 = header_0.w;
    if(_S99 == 2.0f)
    {
        _S91 = true;
    }
    else
    {
        _S91 = _S99 == 3.0f;
    }
    var view_0 : vec3<f32>;
    if(_S91)
    {
        var _S100 : vec4<u32> = vec4<u32>(clamp(vec4<f32>(p00_0.w, p10_0.w, p01_0.w, p11_0.w), vec4<f32>(0.0f), vec4<f32>(1.6777215e+07f)));
        if((camera_0.light_color_0.w) > 0.0f)
        {
            view_0 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
        }
        else
        {
            view_0 = camera_0.eye_0.xyz - position_2;
        }
        (*s_0).sky_visibility_0 = filtered_sky_visibility_0(_S100, t_2, reflect((vec3<f32>(0) - unit_or_0(view_0, (*s_0).normal_1)), (*s_0).normal_1), (*s_0).geometric_normal_0, (*s_0).roughness_1);
    }
    var _S101 : f32 = resolve_visibility_0(position_2, (*s_0).geometric_normal_0, pixel_2, depth_slope_0);
    var irradiance_1 : vec3<f32> = irradiance_0 * vec3<f32>(_S101);
    if((material_0.metallic_roughness_occlusion_cutoff_0.z) == 0.0f)
    {
        _S91 = (all(((material_0.emissive_normal_scale_0.xyz) == vec3<f32>(0.0f))));
    }
    else
    {
        _S91 = false;
    }
    if(_S91)
    {
        if(_S99 == 1.0f)
        {
            _S91 = true;
        }
        else
        {
            _S91 = _S99 == 3.0f;
        }
    }
    else
    {
        _S91 = false;
    }
    if(_S91)
    {
        _S91 = _S90 == u32(0);
    }
    else
    {
        _S91 = false;
    }
    if(_S91)
    {
        _S91 = (abs(camera_0.environment_0.w)) >= 2.0f;
    }
    else
    {
        _S91 = false;
    }
    if(_S91)
    {
        _S91 = ((*s_0).roughness_1) > 0.25f;
    }
    else
    {
        _S91 = false;
    }
    (*s_0).lightmapped_reflection_0 = _S91;
    if(_S91)
    {
        (*s_0).emissive_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
    }
    else
    {
        if(_S90 == u32(0))
        {
            (*s_0).emissive_0 = (*s_0).emissive_0 + irradiance_1 * (*s_0).base_color_0 * vec3<f32>((1.0f - (*s_0).metallic_0)) * vec3<f32>((*s_0).occlusion_0) / vec3<f32>(3.14159274101257324f);
        }
        else
        {
            if(_S90 == u32(1))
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
    var _S102 : f32 = direction_1.z;
    var oct_1 : vec2<f32> = direction_1.xy / vec2<f32>(max(abs(direction_1.x) + abs(direction_1.y) + abs(_S102), 9.99999968265522539e-21f));
    var _S103 : vec2<f32>;
    if(_S102 >= 0.0f)
    {
        _S103 = oct_1;
    }
    else
    {
        _S103 = oct_wrap_0(oct_1);
    }
    return _S103;
}

fn isnan_1( x_4 : vec2<f32>) -> vec2<bool>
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
        result_1[i_2] = isnan_0(x_4[i_2]);
        i_2 = i_2 + i32(1);
    }
    return result_1;
}

fn pack_geometric_normal_0( direction_2 : vec3<f32>) -> f32
{
    var _S104 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_1 : vec2<f32> = oct_encode_0(direction_2) * _S104 + _S104;
    var encoded_2 : vec2<f32>;
    if((any((isnan_1(encoded_1)))))
    {
        encoded_2 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_2 = encoded_1;
    }
    var _S105 : vec2<u32> = vec2<u32>(round(clamp(encoded_2, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S105.x + (((_S105.y) << (u32(7)))))).x);
}

fn scene_gain_0( projection_gain_0 : f32) -> f32
{
    var _S106 : f32;
    if(projection_gain_0 == 0.0f)
    {
        _S106 = 1.0f;
    }
    else
    {
        _S106 = abs(projection_gain_0);
    }
    return _S106;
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
fn main( _S107 : pixelInput_0, @builtin(position) pixel_4 : vec4<f32>, @builtin(front_facing) front_facing_2 : bool) -> GBuffer_0
{
    var _S108 : PixelInput_0;
    _S108.world_position_1 = _S107.world_position_0;
    _S108.world_normal_2 = _S107.world_normal_1;
    _S108.world_tangent_2 = _S107.world_tangent_1;
    _S108.texcoord_2 = _S107.texcoord_1;
    _S108.mirrored_1 = _S107.mirrored_0;
    _S108.lightmap_uv_1 = _S107.lightmap_uv_0;
    _S108.lightmap_slot_1 = _S107.lightmap_slot_0;
    _S108.pixel_3 = pixel_4;
    _S108.front_facing_1 = front_facing_2;
    var depth_slope_1 : vec2<f32> = vec2<f32>(dpdx(_S108.pixel_3.z), dpdy(_S108.pixel_3.z));
    var _S109 : bool = (_S108.front_facing_1) != ((((_S108.mirrored_1) & (u32(1)))) != u32(0));
    _S108.front_facing_1 = _S109;
    var _S110 : MaterialSample_0 = sample_material_0(_S108.world_normal_2, _S108.world_tangent_2, _S108.texcoord_2, _S109);
    var surface_1 : Surface_0 = _S110.surface_0;
    apply_lightmap_0(&(surface_1), _S108.lightmap_slot_1, _S109, _S108.lightmap_uv_1, _S108.world_position_1, _S108.pixel_3.xyz, depth_slope_1);
    apply_lod_coverage_0(_S108.mirrored_1, _S108.pixel_3.xy);
    var result_2 : GBuffer_0;
    result_2.base_metallic_0 = vec4<f32>(surface_1.base_color_0, surface_1.metallic_0);
    result_2.normal_roughness_0 = vec4<f32>(oct_encode_0(surface_1.normal_1), surface_1.roughness_1, pack_geometric_normal_0(surface_1.geometric_normal_0));
    result_2.emissive_occlusion_0 = vec4<f32>(min(surface_1.emissive_0 * vec3<f32>(scene_gain_0(camera_0.light_color_0.w)), vec3<f32>(65504.0f)), surface_1.occlusion_0);
    var r_0 : u32 = u32(round(saturate(surface_1.diffuse_roughness_0) * 65535.0f));
    var _S111 : u32;
    if(surface_1.lightmapped_reflection_0)
    {
        _S111 = u32(128);
    }
    else
    {
        _S111 = u32(0);
    }
    result_2.diffuse_parameters_0 = vec4<f32>(f32(surface_1.diffuse_model_0), f32((r_0 & (u32(255)))), f32((r_0 >> (u32(8)))), f32(_S111 + u32(round((1.0f - surface_1.sky_visibility_0) * 127.0f)))) / vec4<f32>(255.0f);
    return result_2;
}
