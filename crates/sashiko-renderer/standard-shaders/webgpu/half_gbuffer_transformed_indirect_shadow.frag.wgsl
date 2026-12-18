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

@binding(1) @group(1) var normal_image_0 : texture_2d<f32>;

@binding(5) @group(1) var normal_sampler_0 : sampler;

@binding(3) @group(1) var emissive_image_0 : texture_2d<f32>;

@binding(7) @group(1) var emissive_sampler_0 : sampler;

@binding(2) @group(1) var orm_image_0 : texture_2d<f32>;

@binding(6) @group(1) var orm_sampler_0 : sampler;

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

fn rsqrt_0( x_0 : f32) -> f32
{
    return 1.0f / sqrt(x_0);
}

fn unit_or_0( value_0 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_0, value_0);
    var _S1 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S1 = value_0 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S1 = fallback_0;
    }
    return _S1;
}

struct UvGradient_0
{
     uv_0 : vec2<f32>,
     dx_0 : vec2<f32>,
     dy_0 : vec2<f32>,
};

fn UvGradient_x24init_0( uv_1 : vec2<f32>,  dx_1 : vec2<f32>,  dy_1 : vec2<f32>) -> UvGradient_0
{
    var _S2 : UvGradient_0;
    _S2.uv_0 = uv_1;
    _S2.dx_0 = dx_1;
    _S2.dy_0 = dy_1;
    return _S2;
}

fn material_uv_gradient_0( uv_2 : vec2<f32>) -> UvGradient_0
{
    var _S3 : vec2<f32> = (dpdxCoarse((uv_2)));
    var _S4 : vec2<f32> = (dpdyCoarse((uv_2)));
    return UvGradient_x24init_0(uv_2, _S3, _S4);
}

fn isnan_0( x_1 : f32) -> bool
{
    var _S5 : u32 = (bitcast<u32>((x_1)));
    var _S6 : u32 = (_S5 & (u32(8388607)));
    var _S7 : bool;
    if(((((_S5 >> (u32(23)))) & (u32(255)))) == u32(255))
    {
        _S7 = _S6 != u32(0);
    }
    else
    {
        _S7 = false;
    }
    return _S7;
}

fn vt_word_0( atlas_0 : texture_2d<f32>,  dims_0 : vec2<u32>,  word_0 : u32,  kind_0 : u32) -> u32
{
    var _S8 : bool;
    if(kind_0 >= u32(3))
    {
        _S8 = kind_0 <= u32(5);
    }
    else
    {
        _S8 = false;
    }
    var edge_0 : u32;
    if(_S8)
    {
        edge_0 = u32(4);
    }
    else
    {
        edge_0 = u32(1);
    }
    var _S9 : u32 = word_0 * edge_0;
    var _S10 : u32 = dims_0.x;
    var _S11 : u32 = _S9 / _S10;
    var _S12 : u32 = dims_0.y;
    var _S13 : u32 = min((_S11 + u32(1)) * edge_0, _S12);
    var _S14 : u32 = _S9 % _S10;
    var _S15 : vec3<i32> = vec3<i32>(i32(_S14), i32(_S12 - _S13), i32(0));
    var v_0 : vec4<f32> = (textureLoad((atlas_0), ((_S15)).xy, ((_S15)).z));
    if(kind_0 == u32(6))
    {
        return u32(clamp(v_0.x, 0.0f, 65535.0f));
    }
    var c_0 : vec3<f32> = saturate(v_0.xyz);
    if(kind_0 == u32(2))
    {
        _S8 = true;
    }
    else
    {
        _S8 = kind_0 == u32(4);
    }
    var c_1 : vec3<f32>;
    if(_S8)
    {
        c_1 = mix(c_0 * vec3<f32>(12.92000007629394531f), vec3<f32>(1.0549999475479126f) * pow(c_0, vec3<f32>(0.4166666567325592f)) - vec3<f32>(0.05499999970197678f), step(vec3<f32>(0.00313080009073019f), c_0));
    }
    else
    {
        c_1 = c_0;
    }
    if(kind_0 == u32(3))
    {
        _S8 = true;
    }
    else
    {
        _S8 = kind_0 == u32(4);
    }
    if(_S8)
    {
        var _S16 : vec3<u32> = vec3<u32>(round(c_1 * vec3<f32>(31.0f, 63.0f, 31.0f)));
        return ((((((_S16.x) << (u32(11)))) | ((((_S16.y) << (u32(5))))))) | ((_S16.z)));
    }
    var _S17 : vec2<u32> = vec2<u32>(round(c_1.xy * vec2<f32>(255.0f)));
    return ((_S17.x) | ((((_S17.y) << (u32(8))))));
}

fn vt_position_0( atlas_1 : texture_2d<f32>,  dims_1 : vec2<u32>,  tag_0 : u32,  directory_0 : u32,  uv_3 : vec2<f32>,  dx_2 : vec2<f32>,  dy_2 : vec2<f32>) -> vec2<f32>
{
    var kind_1 : u32 = (tag_0 & (u32(7)));
    var _S18 : u32 = vt_word_0(atlas_1, dims_1, directory_0, kind_1);
    var _S19 : u32 = vt_word_0(atlas_1, dims_1, directory_0 + u32(1), kind_1);
    var _S20 : vec2<u32> = vec2<u32>(u32(1));
    var pixels_0 : vec2<u32> = max(vec2<u32>(_S18, _S19), _S20);
    var _S21 : vec2<f32> = vec2<f32>(pixels_0);
    var _S22 : vec2<f32> = dx_2 * _S21;
    var _S23 : vec2<f32> = dy_2 * _S21;
    var _S24 : u32 = u32(clamp(0.5f * log2(max(1.0f, max(dot(_S22, _S22), dot(_S23, _S23)))), 0.0f, 10.0f));
    var _S25 : u32 = (tag_0 & (u32(8)));
    var _S26 : f32;
    if(_S25 != u32(0))
    {
        _S26 = fract(uv_3.x);
    }
    else
    {
        _S26 = saturate(uv_3.x);
    }
    var _S27 : u32 = (tag_0 & (u32(16)));
    var _S28 : f32;
    if(_S27 != u32(0))
    {
        _S28 = fract(uv_3.y);
    }
    else
    {
        _S28 = saturate(uv_3.y);
    }
    var unit_0 : vec2<f32> = vec2<f32>(_S26, _S28);
    var _S29 : vec2<u32> = vec2<u32>(u32(120));
    var _S30 : vec2<u32> = (pixels_0 + vec2<u32>(u32(119))) / _S29;
    var _S31 : vec2<u32> = vec2<u32>(u32(1));
    var _S32 : vec2<u32> = min(vec2<u32>(unit_0 * _S21), pixels_0 - _S31) / _S29;
    var _S33 : u32 = directory_0 + u32(2);
    var tiles_0 : vec2<u32> = _S30;
    var mip_0 : u32 = u32(0);
    var start_0 : u32 = _S33;
    for(;;)
    {
        if(mip_0 <= u32(10))
        {
        }
        else
        {
            break;
        }
        var root_0 : bool = (all((tiles_0 == _S31)));
        var _S34 : bool;
        if(mip_0 >= _S24)
        {
            _S34 = true;
        }
        else
        {
            _S34 = root_0;
        }
        if(_S34)
        {
            var size_0 : vec2<u32> = max((pixels_0 >> (vec2<u32>(mip_0))), _S20);
            var pos_0 : vec2<f32> = unit_0 * vec2<f32>(size_0);
            var tile_0 : vec2<u32> = (_S32 >> (vec2<u32>(mip_0)));
            var _S35 : bool;
            if(root_0)
            {
                _S35 = kind_1 != u32(6);
            }
            else
            {
                _S35 = false;
            }
            var entry_0 : u32;
            if(_S35)
            {
                entry_0 = u32(1);
            }
            else
            {
                var _S36 : u32 = vt_word_0(atlas_1, dims_1, start_0 + tile_0.y * tiles_0.x + tile_0.x, kind_1);
                entry_0 = _S36;
            }
            if(entry_0 != u32(0))
            {
                var _S37 : u32 = max(dims_1.x / u32(128), u32(1));
                var _S38 : u32 = entry_0 - u32(1);
                var _S39 : u32 = _S38 % _S37;
                var _S40 : u32 = _S38 / _S37;
                var origin_0 : vec2<u32> = vec2<u32>(_S39, _S40) * vec2<u32>(u32(128));
                if(kind_1 != u32(6))
                {
                    if(_S25 == u32(0))
                    {
                        pos_0[i32(0)] = clamp(pos_0.x, 0.5f, f32(size_0.x) - 0.5f);
                    }
                    if(_S27 == u32(0))
                    {
                        pos_0[i32(1)] = clamp(pos_0.y, 0.5f, f32(size_0.y) - 0.5f);
                    }
                }
                return vec2<f32>(origin_0 + vec2<u32>(u32(4))) + pos_0 - vec2<f32>(tile_0 * _S29);
            }
        }
        var start_1 : u32 = start_0 + tiles_0.x * tiles_0.y;
        var _S41 : vec2<u32> = ((tiles_0 + _S31) >> (_S31));
        var mip_1 : u32 = mip_0 + u32(1);
        tiles_0 = _S41;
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
    var _S42 : u32 = dims_2[i32(0)];
    var _S43 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((tex_0));((_S42)) = dim.x;((_S43)) = dim.y;};
    dims_2[i32(0)] = _S42;
    dims_2[i32(1)] = _S43;
    var _S44 : vec2<f32> = vt_position_0(tex_0, dims_2, tag_1, u32(0), uv_4, dx_3, dy_3);
    return (textureSampleLevel((tex_0), (state_0), (_S44 / vec2<f32>(dims_2)), (0.0f)));
}

fn rcp_0( x_2 : f32) -> f32
{
    return 1.0f / x_2;
}

fn sample_terrain_0( uv_5 : vec2<f32>,  dx_4 : vec2<f32>,  dy_4 : vec2<f32>,  albedo_0 : ptr<function, vec3<f32>>,  normal_0 : ptr<function, vec3<f32>>,  roughness_0 : ptr<function, f32>)
{
    var local_0 : vec2<f32> = uv_5 * material_0.base_factor_0.xy + material_0.base_factor_0.zw;
    var edge_1 : vec2<f32> = min(local_0, vec2<f32>(1.0f) - local_0) - material_0.metallic_roughness_occlusion_cutoff_0.xx;
    var footprint_0 : vec2<f32> = max(abs(dx_4), abs(dy_4)) * material_0.base_factor_0.xy;
    const _S45 : vec2<f32> = vec2<f32>(1.0f, 0.5f);
    var a_0 : vec2<f32> = local_0 * _S45;
    var b_0 : vec2<f32> = (uv_5 * material_0.emissive_normal_scale_0.xy + material_0.emissive_normal_scale_0.zw) * _S45;
    var _S46 : vec4<f32> = vec4<f32>((saturate(min(edge_1.x, edge_1.y) * 48.0f) * saturate(2.0f - max(footprint_0.x, footprint_0.y) * material_0.metallic_roughness_occlusion_cutoff_0.z)));
    var low_0 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0), (0.0f))), _S46);
    if((((material_0.flags_0.z) & (u32(255)))) == u32(4))
    {
        (*albedo_0) = low_0.xyz;
        (*normal_0) = vec3<f32>(0.0f, 0.0f, 1.0f);
        (*roughness_0) = 1.0f;
        return;
    }
    const next_0 : vec2<f32> = vec2<f32>(0.0f, 0.5f);
    var _S47 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0 + next_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0 + next_0), (0.0f))), _S46);
    const tile_1 : vec2<f32> = vec2<f32>(0.25f, 0.5f);
    var scale_0 : vec2<f32> = tile_1 * vec2<f32>(0.9375f);
    var _S48 : vec2<f32> = fract(uv_5) * scale_0 + tile_1 * vec2<f32>(0.03125f);
    var _S49 : vec3<f32> = vec3<f32>(0.0f);
    (*albedo_0) = _S49;
    (*normal_0) = _S49;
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
            w_0 = _S47[(i_0 & (u32(3)))];
        }
        if(w_0 > 0.0f)
        {
            var coord_0 : vec2<f32> = _S48 + vec2<f32>(f32((i_0 & (u32(3)))), f32((i_0 >> (u32(2))))) * tile_1;
            var _S50 : vec2<f32> = dx_4 * scale_0;
            var _S51 : vec2<f32> = dy_4 * scale_0;
            var packed_0 : vec4<f32> = (textureSampleGrad((normal_image_0), (normal_sampler_0), (coord_0), (_S50), (_S51)));
            (*albedo_0) = (*albedo_0) + vec3<f32>(w_0) * (textureSampleGrad((base_image_0), (material_sampler_0), (coord_0), (_S50), (_S51))).xyz;
            (*normal_0) = (*normal_0) + vec3<f32>(w_0) * (packed_0.xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f));
            (*roughness_0) = (*roughness_0) + w_0 * packed_0.w;
            total_0 = total_0 + w_0;
        }
        i_0 = i_0 + u32(1);
    }
    var inv_0 : f32 = rcp_0(max(total_0, 0.00009999999747379f));
    var _S52 : vec3<f32> = vec3<f32>(inv_0);
    (*albedo_0) = (*albedo_0) * _S52;
    (*normal_0) = (*normal_0) * _S52;
    (*roughness_0) = saturate((*roughness_0) * inv_0);
    return;
}

fn max_direction_magnitude_0( value_1 : vec3<f32>) -> u32
{
    var magnitude_0 : vec3<u32> = ((bitcast<vec3<u32>>((value_1))) & (vec3<u32>(u32(2147483647))));
    return max(max(magnitude_0.x, magnitude_0.y), magnitude_0.z);
}

fn extreme_direction_shift_0( magnitude_1 : u32) -> i32
{
    var _S53 : bool;
    if(magnitude_1 == u32(0))
    {
        _S53 = true;
    }
    else
    {
        _S53 = magnitude_1 >= u32(2139095040);
    }
    if(_S53)
    {
        _S53 = true;
    }
    else
    {
        if(magnitude_1 >= (bitcast<u32>((9.99999993922529029e-09f))))
        {
            _S53 = magnitude_1 <= (bitcast<u32>((1.0e+08f)));
        }
        else
        {
            _S53 = false;
        }
    }
    if(_S53)
    {
        return i32(0);
    }
    return clamp(i32(127) - i32((magnitude_1 >> (u32(23)))), i32(-126), i32(126));
}

fn shift_direction_0( value_2 : vec3<f32>,  shift_0 : i32) -> vec3<f32>
{
    var scaled_0 : vec3<f32> = value_2 * vec3<f32>((bitcast<f32>(((u32(shift_0 + i32(127)) << (u32(23)))))));
    if(shift_0 <= i32(22))
    {
        return scaled_0;
    }
    var bits_0 : vec3<u32> = (bitcast<vec3<u32>>((value_2)));
    return select(scaled_0, (bitcast<vec3<f32>>((((bitcast<vec3<u32>>((vec3<f32>((bits_0 & (vec3<u32>(u32(8388607))))) * vec3<f32>((bitcast<f32>(((u32(shift_0 - i32(22)) << (u32(23)))))))))) | (((bits_0 & (vec3<u32>(u32(2147483648)))))))))), ((bits_0 & (vec3<u32>(u32(2139095040))))) == vec3<u32>(u32(0)));
}

fn scale_extreme_direction_0( value_3 : vec3<f32>) -> vec3<f32>
{
    var shift_1 : i32 = extreme_direction_shift_0(max_direction_magnitude_0(value_3));
    var _S54 : vec3<f32>;
    if(shift_1 == i32(0))
    {
        _S54 = value_3;
    }
    else
    {
        _S54 = shift_direction_0(value_3, shift_1);
    }
    return _S54;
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

fn sample_material_0( world_normal_0 : vec3<f32>,  world_tangent_0 : vec4<f32>,  texcoord_0 : vec2<f32>,  front_facing_0 : bool) -> MaterialSample_0
{
    var _S55 : vec4<f32> = world_tangent_0;
    var grad_0 : UvGradient_0 = material_uv_gradient_0(texcoord_0);
    var _S56 : bool;
    if(!front_facing_0)
    {
        _S56 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S56 = false;
    }
    if(_S56)
    {
        discard;
    }
    var _S57 : vec4<f32> = vec4<f32>(1.0f);
    var base_0 : vec4<f32>;
    if((((material_0.flags_0.z) & (u32(255)))) < u32(3))
    {
        var base_1 : vec4<f32> = material_0.base_factor_0;
        if((((material_0.flags_0.w) & (u32(16)))) == u32(0))
        {
            var _S58 : vec4<f32> = material_texel_0(base_image_0, material_sampler_0, ((material_0.flags_0.z) >> (u32(8))), texcoord_0, grad_0.dx_0, grad_0.dy_0);
            base_0 = base_1 * _S58;
        }
        else
        {
            base_0 = base_1;
        }
    }
    else
    {
        base_0 = _S57;
    }
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S56 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S56 = false;
    }
    if(_S56)
    {
        _S56 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S56 = alpha_0 <= 0.0f;
        }
        else
        {
            _S56 = false;
        }
    }
    if(_S56)
    {
        discard;
    }
    var result_0 : MaterialSample_0;
    var _S59 : f32;
    if(alpha_mode_0 == u32(2))
    {
        _S59 = alpha_0;
    }
    else
    {
        _S59 = 1.0f;
    }
    result_0.output_alpha_0 = _S59;
    var mapped_0 : vec3<f32>;
    var _S60 : bool = (((material_0.flags_0.w) & (u32(8)))) != u32(0);
    result_0.surface_0.leaf_cluster_0 = _S60;
    result_0.surface_0.transmission_0 = 0.0f;
    var orm_0 : vec3<f32>;
    if(_S60)
    {
        var detail_0 : vec4<f32> = material_texel_0(normal_image_0, normal_sampler_0, ((material_0.flags_0.z) >> (u32(13))), texcoord_0, grad_0.dx_0, grad_0.dy_0);
        var xy_0 : vec2<f32> = detail_0.xy * vec2<f32>(2.0f) - vec2<f32>(1.0f);
        mapped_0 = vec3<f32>(xy_0 * vec2<f32>(material_0.emissive_normal_scale_0.w), sqrt(saturate(1.0f - dot(xy_0, xy_0))));
        var _S61 : vec3<f32> = base_0.xyz;
        result_0.surface_0.base_color_0 = _S61;
        result_0.surface_0.roughness_1 = material_0.metallic_roughness_occlusion_cutoff_0.y;
        result_0.surface_0.metallic_0 = 0.0f;
        var _S62 : f32 = mix(1.0f, saturate(detail_0.z), material_0.metallic_roughness_occlusion_cutoff_0.z);
        result_0.surface_0.occlusion_0 = _S62;
        result_0.surface_0.transmission_0 = saturate(detail_0.w);
        result_0.surface_0.emissive_0 = material_0.emissive_normal_scale_0.xyz * _S61 * vec3<f32>(_S62);
    }
    else
    {
        if((((material_0.flags_0.z) & (u32(255)))) >= u32(3))
        {
            var _S63 : vec3<f32> = result_0.surface_0.base_color_0;
            var _S64 : f32 = result_0.surface_0.roughness_1;
            sample_terrain_0(texcoord_0, grad_0.dx_0, grad_0.dy_0, &(_S63), &(mapped_0), &(_S64));
            result_0.surface_0.base_color_0 = _S63;
            result_0.surface_0.roughness_1 = _S64;
            var _S65 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.metallic_roughness_occlusion_cutoff_0.y);
            mapped_0.x = _S65.x;
            mapped_0.y = _S65.y;
            result_0.surface_0.metallic_0 = 0.0f;
            result_0.surface_0.occlusion_0 = 1.0f;
            result_0.surface_0.emissive_0 = vec3<f32>(0.0f);
        }
        else
        {
            result_0.surface_0.base_color_0 = base_0.xyz;
            var _S66 : vec3<f32> = vec3<f32>(1.0f);
            if((((material_0.flags_0.w) & (u32(64)))) == u32(0))
            {
                var _S67 : vec4<f32> = material_texel_0(orm_image_0, orm_sampler_0, ((material_0.flags_0.z) >> (u32(18))), texcoord_0, grad_0.dx_0, grad_0.dy_0);
                orm_0 = _S67.xyz;
            }
            else
            {
                orm_0 = _S66;
            }
            result_0.surface_0.metallic_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.x * orm_0.z, 0.0f, 1.0f);
            result_0.surface_0.roughness_1 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.y * orm_0.y, 0.0f, 1.0f);
            result_0.surface_0.occlusion_0 = mix(1.0f, orm_0.x, clamp(material_0.metallic_roughness_occlusion_cutoff_0.z, 0.0f, 1.0f));
            mapped_0 = vec3<f32>(0.0f, 0.0f, 1.0f);
            if((((material_0.flags_0.w) & (u32(32)))) == u32(0))
            {
                var _S68 : vec4<f32> = material_texel_0(normal_image_0, normal_sampler_0, ((material_0.flags_0.z) >> (u32(13))), texcoord_0, grad_0.dx_0, grad_0.dy_0);
                mapped_0 = _S68.xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f);
                if((((material_0.flags_0.z) & (u32(255)))) != u32(0))
                {
                    if((((material_0.flags_0.z) & (u32(255)))) == u32(2))
                    {
                        mapped_0[i32(1)] = - mapped_0.y;
                    }
                    mapped_0[i32(2)] = sqrt(saturate(1.0f - dot(mapped_0.xy, mapped_0.xy)));
                }
                var _S69 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.emissive_normal_scale_0.w);
                mapped_0.x = _S69.x;
                mapped_0.y = _S69.y;
            }
            result_0.surface_0.emissive_0 = material_0.emissive_normal_scale_0.xyz;
            if((((material_0.flags_0.w) & (u32(128)))) == u32(0))
            {
                var _S70 : vec4<f32> = material_texel_0(emissive_image_0, emissive_sampler_0, ((material_0.flags_0.z) >> (u32(23))), texcoord_0, grad_0.dx_0, grad_0.dy_0);
                result_0.surface_0.emissive_0 = result_0.surface_0.emissive_0 * _S70.xyz;
            }
        }
    }
    result_0.surface_0.diffuse_model_0 = ((material_0.flags_0.w) & (u32(3)));
    if((((material_0.flags_0.w) & (u32(4)))) != u32(0))
    {
        _S59 = f32(((material_0.flags_0.w) >> (u32(8)))) / 65535.0f;
    }
    else
    {
        _S59 = result_0.surface_0.roughness_1;
    }
    result_0.surface_0.diffuse_roughness_0 = _S59;
    var _S71 : vec3<f32> = scale_extreme_direction_0(world_normal_0);
    var _S72 : vec3<f32> = scale_extreme_direction_0(_S55.xyz);
    _S55.x = _S72.x;
    _S55.y = _S72.y;
    _S55.z = _S72.z;
    const _S73 : vec3<f32> = vec3<f32>(0.0f, 0.0f, 1.0f);
    var n_0 : vec3<f32> = unit_or_0(_S71, _S73);
    if(front_facing_0)
    {
        orm_0 = n_0;
    }
    else
    {
        orm_0 = (vec3<f32>(0) - n_0);
    }
    result_0.surface_0.geometric_normal_0 = orm_0;
    var _S74 : vec3<f32> = _S55.xyz - n_0 * vec3<f32>(dot(n_0, _S55.xyz));
    if((abs(n_0.z)) < 0.89999997615814209f)
    {
        orm_0 = unit_or_0(cross(_S73, n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    else
    {
        orm_0 = unit_or_0(cross(vec3<f32>(0.0f, 1.0f, 0.0f), n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    var t_0 : vec3<f32> = unit_or_0(_S74, orm_0);
    var _S75 : vec3<f32> = cross(n_0, t_0);
    if((_S55.w) < 0.0f)
    {
        _S59 = -1.0f;
    }
    else
    {
        _S59 = 1.0f;
    }
    var n_1 : vec3<f32> = unit_or_0(t_0 * vec3<f32>(mapped_0.x) + _S75 * vec3<f32>(_S59) * vec3<f32>(mapped_0.y) + n_0 * vec3<f32>(mapped_0.z), n_0);
    if(front_facing_0)
    {
        _S56 = true;
    }
    else
    {
        _S56 = result_0.surface_0.leaf_cluster_0;
    }
    if(_S56)
    {
        orm_0 = n_1;
    }
    else
    {
        orm_0 = (vec3<f32>(0) - n_1);
    }
    result_0.surface_0.normal_1 = orm_0;
    return result_0;
}

fn leaf_receiver_0( surface_1 : ptr<function, Surface_0>,  plane_0 : vec3<f32>,  to_eye_0 : vec3<f32>)
{
    var _S76 : bool;
    if((*surface_1).leaf_cluster_0)
    {
        _S76 = (dot(plane_0, plane_0)) > 0.0f;
    }
    else
    {
        _S76 = false;
    }
    if(_S76)
    {
        var _S77 : vec3<f32>;
        if((dot(plane_0, to_eye_0)) < 0.0f)
        {
            _S77 = (vec3<f32>(0) - plane_0);
        }
        else
        {
            _S77 = plane_0;
        }
        (*surface_1).geometric_normal_0 = _S77;
    }
    return;
}

fn baked_debug_0() -> u32
{
    if((camera_0.shadow_bias_0.w) >= 16.0f)
    {
        return u32(0);
    }
    return u32(clamp(floor((camera_0.shadow_bias_0.w - 1.0f) * 0.5f), 0.0f, 3.0f));
}

fn probe_load_0( index_0 : u32,  dims_3 : vec2<u32>) -> vec4<f32>
{
    var _S78 : u32 = dims_3.x;
    var _S79 : u32 = min(index_0, _S78 * dims_3.y - u32(1));
    var _S80 : u32 = _S79 % _S78;
    var _S81 : i32 = i32(_S80);
    var _S82 : u32 = _S79 / _S78;
    var _S83 : vec3<i32> = vec3<i32>(_S81, i32(_S82), i32(0));
    return (textureLoad((irradiance_image_0), ((_S83)).xy, ((_S83)).z));
}

fn probe_index_0( value_4 : f32,  maximum_0 : u32) -> u32
{
    var _S84 : f32;
    if(value_4 >= 0.0f)
    {
        _S84 = min(value_4, f32(maximum_0));
    }
    else
    {
        _S84 = 0.0f;
    }
    return u32(_S84);
}

fn baked_blend_0() -> f32
{
    return saturate(camera_0.shadow_bias_0.w - 1.0f - 2.0f * f32(baked_debug_0()));
}

fn surface_texel_0( index_1 : u32,  dims_4 : vec2<u32>,  keys_0 : u32,  phase_0 : f32,  start_2 : u32) -> vec4<f32>
{
    var at_0 : u32 = start_2 + index_1 * keys_0 + u32(phase_0);
    var _S85 : vec4<f32> = probe_load_0(at_0, dims_4);
    var value_5 : vec4<f32> = _S85;
    var _S86 : f32 = fract(phase_0);
    if(_S86 > 0.0f)
    {
        var _S87 : vec3<f32> = value_5.xyz;
        var _S88 : vec4<f32> = probe_load_0(at_0 + u32(1), dims_4);
        var _S89 : vec3<f32> = mix(_S87, _S88.xyz, vec3<f32>(_S86));
        value_5.x = _S89.x;
        value_5.y = _S89.y;
        value_5.z = _S89.z;
    }
    return value_5;
}

fn filtered_sky_visibility_0( masks_0 : vec4<u32>,  t_1 : vec2<f32>,  reflected_0 : vec3<f32>,  normal_2 : vec3<f32>,  roughness_2 : f32) -> f32
{
    if((all((masks_0 == vec4<u32>(u32(0))))))
    {
        return 0.0f;
    }
    var _S90 : vec4<f32> = vec4<f32>(0.0f);
    var _S91 : f32 = roughness_2 * roughness_2;
    var _S92 : f32 = mix(32.0f, 1.0f, _S91);
    var _S93 : vec3<f32> = unit_or_0(mix(reflected_0, normal_2, vec3<f32>(_S91)), normal_2);
    var bit_0 : u32 = u32(0);
    var visible_0 : vec4<f32> = _S90;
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
        var _S94 : f32;
        if(((bit_0 & (u32(4)))) == u32(0))
        {
            _S94 = 1.0f;
        }
        else
        {
            _S94 = -1.0f;
        }
        var _S95 : f32;
        if(((bit_0 & (u32(2)))) == u32(0))
        {
            _S95 = 0.5f;
        }
        else
        {
            _S95 = -0.5f;
        }
        var _S96 : f32;
        if(((bit_0 & (u32(1)))) == u32(0))
        {
            _S96 = 0.5f;
        }
        else
        {
            _S96 = -0.5f;
        }
        var d_0 : vec3<f32> = vec3<f32>(_S94, _S95, _S96) * vec3<f32>(0.81649655103683472f);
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
            w_1 = pow(saturate(dot(_S93, d_1)), _S92);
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
    var _S97 : f32 = t_1.x;
    var _S98 : f32 = 1.0f - _S97;
    var _S99 : f32 = t_1.y;
    var _S100 : f32 = 1.0f - _S99;
    return saturate(dot(visible_0, vec4<f32>(_S98 * _S100, _S97 * _S100, _S98 * _S99, _S97 * _S99)) / max(total_1, 9.99999968265522539e-21f));
}

fn shadow_texel_0( at_1 : u32,  width_0 : u32) -> vec4<f32>
{
    var _S101 : u32 = at_1 % width_0;
    var _S102 : i32 = i32(_S101);
    var _S103 : u32 = at_1 / width_0;
    var _S104 : vec3<i32> = vec3<i32>(_S102, i32(_S103), i32(0));
    return (textureLoad((shadow_table_0), ((_S104)).xy, ((_S104)).z));
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S105 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S105 = 1.0f;
    }
    else
    {
        _S105 = -1.0f;
    }
    var _S106 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S106 = 1.0f;
    }
    else
    {
        _S106 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S105, _S106);
}

fn oct_decode_0( oct_0 : vec2<f32>) -> vec3<f32>
{
    var _S107 : vec3<f32> = vec3<f32>(oct_0, 1.0f - abs(oct_0.x) - abs(oct_0.y));
    var direction_0 : vec3<f32> = _S107;
    if((_S107.z) < 0.0f)
    {
        var _S108 : vec2<f32> = oct_wrap_0(oct_0);
        direction_0.x = _S108.x;
        direction_0.y = _S108.y;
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
    var _S109 : vec4<f32> = shadow_texel_0(u32(0), width_1);
    var _S110 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S109.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S111 : vec4<f32> = shadow_texel_0(u32(1) + _S110.y * u32(16) + _S110.x, width_1);
    var range_0 : vec2<f32> = _S111.xy;
    var _S112 : u32 = texels_0 * u32(4);
    var _S113 : u32 = min(u32(range_0.x), _S112);
    var _S114 : u32 = min(u32(range_0.y), _S112 - _S113);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S114)
        {
        }
        else
        {
            break;
        }
        var word_1 : u32 = _S113 + j_0;
        var _S115 : vec4<f32> = shadow_texel_0(word_1 / u32(4), width_1);
        var _S116 : u32 = min(u32(_S115[word_1 % u32(4)]), texels_0 - u32(3));
        var a_1 : vec4<f32> = shadow_texel_0(_S116, width_1);
        var _S117 : vec4<f32> = shadow_texel_0(_S116 + u32(1), width_1);
        var _S118 : vec3<f32> = a_1.xyz;
        var segment_0 : vec3<f32> = _S117.xyz - _S118;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S116 + u32(2), width_1);
        var delta_0 : vec3<f32> = _S118 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S118, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S119 : f32 = a_1.w;
        var _S120 : bool;
        if(distance_0 >= (6.0f * _S119))
        {
            _S120 = true;
        }
        else
        {
            _S120 = (dot(delta_0, normal_3)) <= (- _S119);
        }
        if(_S120)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S121 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S121);
        var ratio_0 : f32 = saturate(_S119 / _S121);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S119)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_3)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn resolve_visibility_0( position_1 : vec3<f32>,  normal_4 : vec3<f32>,  pixel_1 : vec3<f32>,  slope_0 : vec2<f32>) -> f32
{
    var w_2 : u32;
    var h_0 : u32;
    {var dim = textureDimensions((half_shadow_0));((w_2)) = dim.x;((h_0)) = dim.y;};
    var _S122 : vec2<f32> = vec2<f32>(f32(w_2), f32(h_0));
    var _S123 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var scale_1 : vec2<f32> = _S122 / _S123.zw;
    var _S124 : vec2<f32> = pixel_1.xy;
    var _S125 : vec2<f32> = vec2<f32>(0.5f);
    var _S126 : vec2<f32> = _S124 * scale_1 - _S125;
    var tw_0 : u32;
    var th_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((tw_0)) = dim.x;((th_0)) = dim.y;};
    var _S127 : vec4<f32> = shadow_texel_0(u32(0), tw_0);
    var _S128 : vec2<u32> = vec2<u32>(clamp(_S124 * _S127.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S129 : u32 = u32(1) + _S128.y * u32(16) + _S128.x;
    var _S130 : bool;
    if(_S129 >= (tw_0 * th_0))
    {
        _S130 = true;
    }
    else
    {
        var _S131 : vec4<f32> = shadow_texel_0(_S129, tw_0);
        _S130 = (_S131.y) == 0.0f;
    }
    if(_S130)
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
            var texel_0 : vec2<i32> = clamp(vec2<i32>(floor(_S126)) + vec2<i32>(x_3, y_0), vec2<i32>(i32(0), i32(0)), vec2<i32>(i32(w_2 - u32(1)), i32(h_0 - u32(1))));
            var _S132 : vec3<i32> = vec3<i32>(texel_0, i32(0));
            var sample_0 : vec4<f32> = (textureLoad((half_shadow_0), ((_S132)).xy, ((_S132)).z));
            var z_0 : f32 = (sample_0.y + sample_0.z) / 1024.0f;
            var projected_0 : f32 = pixel_1.z + dot((vec2<f32>(texel_0) + _S125) / scale_1 - _S124, slope_0);
            var _S133 : f32 = sample_0.w;
            if(_S133 == 0.0f)
            {
                _S130 = true;
            }
            else
            {
                _S130 = (abs(z_0 - projected_0)) > 9.99999997475242708e-07f;
            }
            var _S134 : bool;
            if(_S130)
            {
                _S134 = true;
            }
            else
            {
                _S134 = (dot(normal_4, unpack_geometric_normal_0(_S133))) < 0.98000001907348633f;
            }
            if(_S134)
            {
                x_3 = x_3 + i32(1);
                continue;
            }
            var _S135 : vec2<f32> = fract(_S126);
            var weights_0 : vec2<f32> = mix(vec2<f32>(1.0f) - _S135, _S135, vec2<f32>(f32(x_3), f32(y_0)));
            var weight_0 : f32 = weights_0.x * weights_0.y;
            var _S136 : f32 = sample_0.x;
            var visibility_2 : f32 = visibility_1 + _S136 * weight_0;
            var total_5 : f32 = total_4 + weight_0;
            var _S137 : f32 = max(highest_1, _S136);
            lowest_1 = min(lowest_1, _S136);
            highest_1 = _S137;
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
        _S130 = (highest_0 - lowest_0) < 0.10000000149011612f;
    }
    else
    {
        _S130 = false;
    }
    if(_S130)
    {
        return visibility_0 / total_3;
    }
    var _S138 : f32 = indirect_visibility_0(position_1, normal_4, _S124);
    return _S138;
}

fn apply_lightmap_0( s_0 : ptr<function, Surface_0>,  slot_0 : u32,  front_0 : bool,  uv_6 : vec2<f32>,  grad_1 : vec4<f32>,  position_2 : vec3<f32>,  pixel_2 : vec3<f32>,  depth_slope_0 : vec2<f32>)
{
    (*s_0).lightmapped_reflection_0 = false;
    (*s_0).sky_visibility_0 = 1.0f;
    var _S139 : u32 = baked_debug_0();
    if(_S139 > u32(0))
    {
        (*s_0).occlusion_0 = 1.0f;
        (*s_0).emissive_0 = vec3<f32>(0.0f);
    }
    var _S140 : bool;
    if(slot_0 == u32(0))
    {
        _S140 = true;
    }
    else
    {
        _S140 = (camera_0.shadow_bias_0.w) == 0.0f;
    }
    if(_S140)
    {
        _S140 = true;
    }
    else
    {
        _S140 = (camera_0.shadow_bias_0.w) >= 16.0f;
    }
    if(_S140)
    {
        return;
    }
    var dims_5 : vec2<u32>;
    var _S141 : u32 = dims_5[i32(0)];
    var _S142 : u32 = dims_5[i32(1)];
    {var dim = textureDimensions((irradiance_image_0));((_S141)) = dim.x;((_S142)) = dim.y;};
    dims_5[i32(0)] = _S141;
    dims_5[i32(1)] = _S142;
    var p00_0 : vec4<f32>;
    var p10_0 : vec4<f32>;
    var p01_0 : vec4<f32>;
    var p11_0 : vec4<f32>;
    var header_0 : vec4<f32>;
    var t_2 : vec2<f32>;
    if(((slot_0 & (u32(2147483648)))) != u32(0))
    {
        var _S143 : vec4<f32> = vec4<f32>(0.0f, 0.0f, 0.0f, f32((((slot_0 >> (u32(28)))) & (u32(3)))));
        var _S144 : vec2<f32> = vt_position_0(irradiance_image_0, dims_5, u32(6), (slot_0 & (u32(268435455))), uv_6, grad_1.xy, grad_1.zw);
        var xy_1 : vec2<f32> = _S144 - vec2<f32>(0.5f);
        var _S145 : vec2<u32> = vec2<u32>(u32(1));
        var at_2 : vec2<u32> = min(vec2<u32>(max(xy_1, vec2<f32>(0.0f))), dims_5 - _S145);
        var next_1 : vec2<u32> = min(at_2 + _S145, dims_5 - _S145);
        var _S146 : vec3<i32> = vec3<i32>(vec2<i32>(at_2), i32(0));
        var _S147 : vec3<i32> = vec3<i32>(i32(next_1.x), i32(at_2.y), i32(0));
        var _S148 : vec4<f32> = (textureLoad((irradiance_image_0), ((_S147)).xy, ((_S147)).z));
        var _S149 : vec3<i32> = vec3<i32>(i32(at_2.x), i32(next_1.y), i32(0));
        var _S150 : vec4<f32> = (textureLoad((irradiance_image_0), ((_S149)).xy, ((_S149)).z));
        var _S151 : vec3<i32> = vec3<i32>(vec2<i32>(next_1), i32(0));
        var _S152 : vec4<f32> = (textureLoad((irradiance_image_0), ((_S151)).xy, ((_S151)).z));
        var _S153 : vec2<f32> = fract(xy_1);
        p00_0 = (textureLoad((irradiance_image_0), ((_S146)).xy, ((_S146)).z));
        p10_0 = _S148;
        t_2 = _S153;
        p01_0 = _S150;
        p11_0 = _S152;
        header_0 = _S143;
    }
    else
    {
        var last_0 : u32 = dims_5.x * dims_5.y - u32(1);
        var header_1 : vec4<f32> = probe_load_0(u32(0), dims_5);
        if(slot_0 > (probe_index_0(header_1.x, last_0 / u32(2))))
        {
            return;
        }
        var keys_1 : u32 = clamp(probe_index_0(header_1.y, u32(16)), u32(1), u32(16));
        var start_3 : u32 = probe_index_0(header_1.z, last_0);
        var _S154 : u32 = u32(2) * slot_0;
        var rect_0 : vec4<f32> = probe_load_0(_S154 - u32(1), dims_5);
        var blend_0 : f32;
        if(front_0)
        {
            blend_0 = rect_0.x;
        }
        else
        {
            blend_0 = rect_0.z;
        }
        var origin_1 : u32 = probe_index_0(blend_0, last_0);
        if(front_0)
        {
            blend_0 = rect_0.y;
        }
        else
        {
            blend_0 = rect_0.w;
        }
        var pitch_0 : u32 = probe_index_0(blend_0, u32(2048));
        var _S155 : vec4<f32> = probe_load_0(_S154, dims_5);
        var coord_1 : vec2<f32> = saturate(uv_6) * clamp(_S155.xy, vec2<f32>(1.0f), vec2<f32>(2048.0f)) - vec2<f32>(0.5f);
        var _S156 : vec2<i32> = vec2<i32>(floor(coord_1));
        var i_1 : u32 = u32(i32(origin_1) + _S156.x + _S156.y * i32(pitch_0));
        if((camera_0.shadow_bias_0.w) < 0.0f)
        {
            blend_0 = saturate(-1.0f - camera_0.shadow_bias_0.w);
        }
        else
        {
            blend_0 = baked_blend_0();
        }
        var phase_1 : f32 = blend_0 * f32(keys_1 - u32(1));
        var _S157 : vec4<f32> = surface_texel_0(i_1, dims_5, keys_1, phase_1, start_3);
        var _S158 : vec4<f32> = surface_texel_0(i_1 + u32(1), dims_5, keys_1, phase_1, start_3);
        var _S159 : u32 = i_1 + pitch_0;
        var _S160 : vec4<f32> = surface_texel_0(_S159, dims_5, keys_1, phase_1, start_3);
        var _S161 : vec4<f32> = surface_texel_0(_S159 + u32(1), dims_5, keys_1, phase_1, start_3);
        var _S162 : vec2<f32> = fract(coord_1);
        p00_0 = _S157;
        p10_0 = _S158;
        t_2 = _S162;
        p01_0 = _S160;
        p11_0 = _S161;
        header_0 = header_1;
    }
    var _S163 : vec3<f32> = vec3<f32>(t_2.x);
    var irradiance_0 : vec3<f32> = mix(mix(p00_0.xyz, p10_0.xyz, _S163), mix(p01_0.xyz, p11_0.xyz, _S163), vec3<f32>(t_2.y));
    var _S164 : f32 = header_0.w;
    if(_S164 == 2.0f)
    {
        _S140 = true;
    }
    else
    {
        _S140 = _S164 == 3.0f;
    }
    var view_0 : vec3<f32>;
    if(_S140)
    {
        var _S165 : vec4<u32> = vec4<u32>(clamp(vec4<f32>(p00_0.w, p10_0.w, p01_0.w, p11_0.w), vec4<f32>(0.0f), vec4<f32>(1.6777215e+07f)));
        if((camera_0.light_color_0.w) > 0.0f)
        {
            view_0 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
        }
        else
        {
            view_0 = camera_0.eye_0.xyz - position_2;
        }
        (*s_0).sky_visibility_0 = filtered_sky_visibility_0(_S165, t_2, reflect((vec3<f32>(0) - unit_or_0(view_0, (*s_0).normal_1)), (*s_0).normal_1), (*s_0).geometric_normal_0, (*s_0).roughness_1);
    }
    var _S166 : f32 = resolve_visibility_0(position_2, (*s_0).geometric_normal_0, pixel_2, depth_slope_0);
    var irradiance_1 : vec3<f32> = irradiance_0 * vec3<f32>(_S166);
    if((material_0.metallic_roughness_occlusion_cutoff_0.z) == 0.0f)
    {
        _S140 = (all(((material_0.emissive_normal_scale_0.xyz) == vec3<f32>(0.0f))));
    }
    else
    {
        _S140 = false;
    }
    if(_S140)
    {
        if(_S164 == 1.0f)
        {
            _S140 = true;
        }
        else
        {
            _S140 = _S164 == 3.0f;
        }
    }
    else
    {
        _S140 = false;
    }
    if(_S140)
    {
        _S140 = _S139 == u32(0);
    }
    else
    {
        _S140 = false;
    }
    if(_S140)
    {
        _S140 = (abs(camera_0.environment_0.w)) >= 2.0f;
    }
    else
    {
        _S140 = false;
    }
    if(_S140)
    {
        _S140 = ((*s_0).roughness_1) > 0.25f;
    }
    else
    {
        _S140 = false;
    }
    (*s_0).lightmapped_reflection_0 = _S140;
    if(_S140)
    {
        (*s_0).emissive_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
    }
    else
    {
        if(_S139 == u32(0))
        {
            (*s_0).emissive_0 = (*s_0).emissive_0 + irradiance_1 * (*s_0).base_color_0 * vec3<f32>((1.0f - (*s_0).metallic_0)) * vec3<f32>((*s_0).occlusion_0) / vec3<f32>(3.14159274101257324f);
        }
        else
        {
            if(_S139 == u32(1))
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

fn apply_lod_coverage_0( flags_2 : u32,  position_3 : vec2<f32>)
{
    var transition_0 : u32 = (flags_2 >> (u32(1)));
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
    var _S167 : f32 = direction_1.z;
    var oct_1 : vec2<f32> = direction_1.xy / vec2<f32>(max(abs(direction_1.x) + abs(direction_1.y) + abs(_S167), 9.99999968265522539e-21f));
    var _S168 : vec2<f32>;
    if(_S167 >= 0.0f)
    {
        _S168 = oct_1;
    }
    else
    {
        _S168 = oct_wrap_0(oct_1);
    }
    return _S168;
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
    var _S169 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_1 : vec2<f32> = oct_encode_0(direction_2) * _S169 + _S169;
    var encoded_2 : vec2<f32>;
    if((any((isnan_1(encoded_1)))))
    {
        encoded_2 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_2 = encoded_1;
    }
    var _S170 : vec2<u32> = vec2<u32>(round(clamp(encoded_2, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S170.x + (((_S170.y) << (u32(7)))))).x);
}

fn scene_gain_0( projection_gain_0 : f32) -> f32
{
    var _S171 : f32;
    if(projection_gain_0 == 0.0f)
    {
        _S171 = 1.0f;
    }
    else
    {
        _S171 = abs(projection_gain_0);
    }
    return _S171;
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
fn main( _S172 : pixelInput_0, @builtin(position) pixel_4 : vec4<f32>, @builtin(front_facing) front_facing_2 : bool) -> GBuffer_0
{
    var _S173 : PixelInput_0;
    _S173.world_position_1 = _S172.world_position_0;
    _S173.world_normal_2 = _S172.world_normal_1;
    _S173.world_tangent_2 = _S172.world_tangent_1;
    _S173.texcoord_2 = _S172.texcoord_1;
    _S173.mirrored_1 = _S172.mirrored_0;
    _S173.lightmap_uv_1 = _S172.lightmap_uv_0;
    _S173.lightmap_slot_1 = _S172.lightmap_slot_0;
    _S173.pixel_3 = pixel_4;
    _S173.front_facing_1 = front_facing_2;
    var depth_slope_1 : vec2<f32> = vec2<f32>(dpdx(_S173.pixel_3.z), dpdy(_S173.pixel_3.z));
    var _S174 : bool = (_S173.front_facing_1) != ((((_S173.mirrored_1) & (u32(1)))) != u32(0));
    _S173.front_facing_1 = _S174;
    var plane_1 : vec3<f32> = unit_or_0(cross(dpdx(_S173.world_position_1), dpdy(_S173.world_position_1)), vec3<f32>(0.0f, 0.0f, 0.0f));
    var lightmap_0 : UvGradient_0 = material_uv_gradient_0(_S173.lightmap_uv_1);
    var lightmap_grad_0 : vec4<f32> = vec4<f32>(lightmap_0.dx_0, lightmap_0.dy_0);
    var _S175 : MaterialSample_0 = sample_material_0(_S173.world_normal_2, _S173.world_tangent_2, _S173.texcoord_2, _S174);
    var surface_2 : Surface_0 = _S175.surface_0;
    var _S176 : vec3<f32>;
    if((camera_0.light_color_0.w) > 0.0f)
    {
        _S176 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
    }
    else
    {
        _S176 = camera_0.eye_0.xyz - _S173.world_position_1;
    }
    leaf_receiver_0(&(surface_2), plane_1, _S176);
    apply_lightmap_0(&(surface_2), _S173.lightmap_slot_1, _S173.front_facing_1, _S173.lightmap_uv_1, lightmap_grad_0, _S173.world_position_1, _S173.pixel_3.xyz, depth_slope_1);
    apply_lod_coverage_0(_S173.mirrored_1, _S173.pixel_3.xy);
    var result_2 : GBuffer_0;
    result_2.base_metallic_0 = vec4<f32>(surface_2.base_color_0, surface_2.metallic_0);
    result_2.normal_roughness_0 = vec4<f32>(oct_encode_0(surface_2.normal_1), surface_2.roughness_1, pack_geometric_normal_0(surface_2.geometric_normal_0));
    result_2.emissive_occlusion_0 = vec4<f32>(min(surface_2.emissive_0 * vec3<f32>(scene_gain_0(camera_0.light_color_0.w)), vec3<f32>(65504.0f)), surface_2.occlusion_0);
    var r_0 : u32 = u32(round(saturate(surface_2.diffuse_roughness_0) * 65535.0f));
    var _S177 : u32;
    if(surface_2.lightmapped_reflection_0)
    {
        _S177 = u32(128);
    }
    else
    {
        _S177 = u32(0);
    }
    var reflection_0 : u32 = _S177 + u32(round((1.0f - surface_2.sky_visibility_0) * 127.0f));
    var _S178 : u32 = surface_2.diffuse_model_0;
    if(surface_2.leaf_cluster_0)
    {
        _S177 = (u32(4) | (((u32(round(surface_2.transmission_0 * 31.0f)) << (u32(3))))));
    }
    else
    {
        _S177 = u32(0);
    }
    result_2.diffuse_parameters_0 = vec4<f32>(f32((_S178 | (_S177))), f32((r_0 & (u32(255)))), f32((r_0 >> (u32(8)))), f32(reflection_0)) / vec4<f32>(255.0f);
    return result_2;
}
