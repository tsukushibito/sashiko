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

fn shadow_texel_0( at_0 : u32,  width_0 : u32) -> vec4<f32>
{
    var _S1 : u32 = at_0 % width_0;
    var _S2 : i32 = i32(_S1);
    var _S3 : u32 = at_0 / width_0;
    var _S4 : vec3<i32> = vec3<i32>(_S2, i32(_S3), i32(0));
    return (textureLoad((shadow_table_0), ((_S4)).xy, ((_S4)).z));
}

fn isnan_0( x_0 : f32) -> bool
{
    var _S5 : u32 = (bitcast<u32>((x_0)));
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

fn vt_position_0( atlas_1 : texture_2d<f32>,  dims_1 : vec2<u32>,  tag_0 : u32,  directory_0 : u32,  uv_0 : vec2<f32>,  dx_0 : vec2<f32>,  dy_0 : vec2<f32>) -> vec2<f32>
{
    var kind_1 : u32 = (tag_0 & (u32(7)));
    var _S18 : u32 = vt_word_0(atlas_1, dims_1, directory_0, kind_1);
    var _S19 : u32 = vt_word_0(atlas_1, dims_1, directory_0 + u32(1), kind_1);
    var _S20 : vec2<u32> = vec2<u32>(u32(1));
    var pixels_0 : vec2<u32> = max(vec2<u32>(_S18, _S19), _S20);
    var _S21 : vec2<f32> = vec2<f32>(pixels_0);
    var _S22 : vec2<f32> = dx_0 * _S21;
    var _S23 : vec2<f32> = dy_0 * _S21;
    var _S24 : u32 = u32(clamp(0.5f * log2(max(1.0f, max(dot(_S22, _S22), dot(_S23, _S23)))), 0.0f, 10.0f));
    var _S25 : u32 = (tag_0 & (u32(8)));
    var _S26 : f32;
    if(_S25 != u32(0))
    {
        _S26 = fract(uv_0.x);
    }
    else
    {
        _S26 = saturate(uv_0.x);
    }
    var _S27 : u32 = (tag_0 & (u32(16)));
    var _S28 : f32;
    if(_S27 != u32(0))
    {
        _S28 = fract(uv_0.y);
    }
    else
    {
        _S28 = saturate(uv_0.y);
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

fn material_texel_0( tex_0 : texture_2d<f32>,  state_0 : sampler,  flags_1 : u32,  uv_1 : vec2<f32>,  dx_1 : vec2<f32>,  dy_1 : vec2<f32>) -> vec4<f32>
{
    var tag_1 : u32 = (flags_1 & (u32(31)));
    if(tag_1 == u32(0))
    {
        return (textureSampleGrad((tex_0), (state_0), (uv_1), (dx_1), (dy_1)));
    }
    var dims_2 : vec2<u32>;
    var _S42 : u32 = dims_2[i32(0)];
    var _S43 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((tex_0));((_S42)) = dim.x;((_S43)) = dim.y;};
    dims_2[i32(0)] = _S42;
    dims_2[i32(1)] = _S43;
    var _S44 : vec2<f32> = vt_position_0(tex_0, dims_2, tag_1, u32(0), uv_1, dx_1, dy_1);
    return (textureSampleLevel((tex_0), (state_0), (_S44 / vec2<f32>(dims_2)), (0.0f)));
}

fn max_direction_magnitude_0( value_0 : vec3<f32>) -> u32
{
    var magnitude_0 : vec3<u32> = ((bitcast<vec3<u32>>((value_0))) & (vec3<u32>(u32(2147483647))));
    return max(max(magnitude_0.x, magnitude_0.y), magnitude_0.z);
}

fn extreme_direction_shift_0( magnitude_1 : u32) -> i32
{
    var _S45 : bool;
    if(magnitude_1 == u32(0))
    {
        _S45 = true;
    }
    else
    {
        _S45 = magnitude_1 >= u32(2139095040);
    }
    if(_S45)
    {
        _S45 = true;
    }
    else
    {
        if(magnitude_1 >= (bitcast<u32>((9.99999993922529029e-09f))))
        {
            _S45 = magnitude_1 <= (bitcast<u32>((1.0e+08f)));
        }
        else
        {
            _S45 = false;
        }
    }
    if(_S45)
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
    var _S46 : vec3<f32>;
    if(shift_1 == i32(0))
    {
        _S46 = value_2;
    }
    else
    {
        _S46 = shift_direction_0(value_2, shift_1);
    }
    return _S46;
}

fn rsqrt_0( x_1 : f32) -> f32
{
    return 1.0f / sqrt(x_1);
}

fn unit_or_0( value_3 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_3, value_3);
    var _S47 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S47 = value_3 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S47 = fallback_0;
    }
    return _S47;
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

fn sample_material_0( world_normal_0 : vec3<f32>,  world_tangent_0 : vec4<f32>,  texcoord_0 : vec2<f32>,  front_facing_0 : bool,  pixel_scale_0 : vec2<f32>) -> MaterialSample_0
{
    var dx_2 : vec2<f32> = dpdx(texcoord_0) * vec2<f32>(pixel_scale_0.x);
    var dy_2 : vec2<f32> = dpdy(texcoord_0) * vec2<f32>(pixel_scale_0.y);
    var _S48 : bool;
    if(!front_facing_0)
    {
        _S48 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S48 = false;
    }
    if(_S48)
    {
        discard;
    }
    var _S49 : vec4<f32> = vec4<f32>(1.0f);
    var base_0 : vec4<f32>;
    if((((material_0.flags_0.z) & (u32(255)))) < u32(3))
    {
        var _S50 : vec4<f32> = material_0.base_factor_0;
        var _S51 : vec4<f32> = material_texel_0(base_image_0, material_sampler_0, ((material_0.flags_0.z) >> (u32(8))), texcoord_0, dx_2, dy_2);
        base_0 = _S50 * _S51;
    }
    else
    {
        base_0 = _S49;
    }
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S48 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S48 = false;
    }
    if(_S48)
    {
        _S48 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S48 = alpha_0 <= 0.0f;
        }
        else
        {
            _S48 = false;
        }
    }
    if(_S48)
    {
        discard;
    }
    var _S52 : vec3<f32> = vec3<f32>(0.0f);
    var _S53 : Surface_0 = Surface_0( _S52, _S52, _S52, _S52, 0.0f, 0.0f, u32(0), 0.0f, 0.0f, false, 0.0f );
    var result_0 : MaterialSample_0;
    result_0.surface_0 = _S53;
    result_0.output_alpha_0 = 0.0f;
    var geometric_0 : vec3<f32> = unit_or_0(scale_extreme_direction_0(world_normal_0), vec3<f32>(0.0f, 0.0f, 1.0f));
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

fn apply_lod_coverage_0( flags_2 : u32,  position_0 : vec2<f32>)
{
    var transition_0 : u32 = (flags_2 >> (u32(1)));
    if(transition_0 != u32(0))
    {
        if(((fract(52.98199844360351562f * fract(dot(floor(position_0), vec2<f32>(0.06711000204086304f, 0.00584000023081899f))))) < (f32((transition_0 & (u32(255)))) / 255.0f)) == (((transition_0 & (u32(256)))) != u32(0)))
        {
            discard;
        }
    }
    return;
}

fn indirect_visibility_0( position_1 : vec3<f32>,  normal_1 : vec3<f32>,  pixel_0 : vec2<f32>) -> f32
{
    var width_1 : u32;
    var height_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_1)) = dim.x;((height_0)) = dim.y;};
    var texels_0 : u32 = width_1 * height_0;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S55 : vec4<f32> = shadow_texel_0(u32(0), width_1);
    var _S56 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S55.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S57 : vec4<f32> = shadow_texel_0(u32(1) + _S56.y * u32(16) + _S56.x, width_1);
    var range_0 : vec2<f32> = _S57.xy;
    var _S58 : u32 = texels_0 * u32(4);
    var _S59 : u32 = min(u32(range_0.x), _S58);
    var _S60 : u32 = min(u32(range_0.y), _S58 - _S59);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S60)
        {
        }
        else
        {
            break;
        }
        var word_1 : u32 = _S59 + j_0;
        var _S61 : vec4<f32> = shadow_texel_0(word_1 / u32(4), width_1);
        var _S62 : u32 = min(u32(_S61[word_1 % u32(4)]), texels_0 - u32(3));
        var a_0 : vec4<f32> = shadow_texel_0(_S62, width_1);
        var _S63 : vec4<f32> = shadow_texel_0(_S62 + u32(1), width_1);
        var _S64 : vec3<f32> = a_0.xyz;
        var segment_0 : vec3<f32> = _S63.xyz - _S64;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S62 + u32(2), width_1);
        var delta_0 : vec3<f32> = _S64 + segment_0 * vec3<f32>(saturate(dot(position_1 - _S64, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_1;
        var distance_0 : f32 = length(delta_0);
        var _S65 : f32 = a_0.w;
        var _S66 : bool;
        if(distance_0 >= (6.0f * _S65))
        {
            _S66 = true;
        }
        else
        {
            _S66 = (dot(delta_0, normal_1)) <= (- _S65);
        }
        if(_S66)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S67 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S67);
        var ratio_0 : f32 = saturate(_S65 / _S67);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S65)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_1)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S68 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S68 = 1.0f;
    }
    else
    {
        _S68 = -1.0f;
    }
    var _S69 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S69 = 1.0f;
    }
    else
    {
        _S69 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S68, _S69);
}

fn oct_encode_0( direction_0 : vec3<f32>) -> vec2<f32>
{
    var _S70 : f32 = direction_0.z;
    var oct_0 : vec2<f32> = direction_0.xy / vec2<f32>(max(abs(direction_0.x) + abs(direction_0.y) + abs(_S70), 9.99999968265522539e-21f));
    var _S71 : vec2<f32>;
    if(_S70 >= 0.0f)
    {
        _S71 = oct_0;
    }
    else
    {
        _S71 = oct_wrap_0(oct_0);
    }
    return _S71;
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
    var _S72 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_0 : vec2<f32> = oct_encode_0(direction_1) * _S72 + _S72;
    var encoded_1 : vec2<f32>;
    if((any((isnan_1(encoded_0)))))
    {
        encoded_1 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_1 = encoded_0;
    }
    var _S73 : vec2<u32> = vec2<u32>(round(clamp(encoded_1, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S73.x + (((_S73.y) << (u32(7)))))).x);
}

fn half_receiver_0( position_2 : vec3<f32>,  normal_2 : vec3<f32>,  pixel_1 : vec3<f32>) -> vec4<f32>
{
    var _S74 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var full_extent_0 : vec2<f32> = _S74.zw;
    var scaled_depth_0 : f32 = pixel_1.z * 1024.0f;
    var _S75 : f32 = indirect_visibility_0(position_2, normal_2, pixel_1.xy * full_extent_0 / ceil(full_extent_0 * vec2<f32>(0.5f)));
    return vec4<f32>(_S75, floor(scaled_depth_0), fract(scaled_depth_0), pack_geometric_normal_0(normal_2));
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
     pixel_2 : vec4<f32>,
     front_facing_1 : bool,
};

@fragment
fn main( _S76 : pixelInput_0, @builtin(position) pixel_3 : vec4<f32>, @builtin(front_facing) front_facing_2 : bool) -> pixelOutput_0
{
    var _S77 : PixelInput_0;
    _S77.world_position_1 = _S76.world_position_0;
    _S77.world_normal_2 = _S76.world_normal_1;
    _S77.world_tangent_2 = _S76.world_tangent_1;
    _S77.texcoord_2 = _S76.texcoord_1;
    _S77.mirrored_1 = _S76.mirrored_0;
    _S77.lightmap_uv_1 = _S76.lightmap_uv_0;
    _S77.lightmap_slot_1 = _S76.lightmap_slot_0;
    _S77.pixel_2 = pixel_3;
    _S77.front_facing_1 = front_facing_2;
    var _S78 : bool = (_S77.front_facing_1) != ((((_S77.mirrored_1) & (u32(1)))) != u32(0));
    _S77.front_facing_1 = _S78;
    var _S79 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var _S80 : vec2<f32> = ceil(_S79.zw * vec2<f32>(0.5f));
    var _S81 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var sampled_0 : MaterialSample_0 = sample_material_0(_S77.world_normal_2, _S77.world_tangent_2, _S77.texcoord_2, _S78, _S80 / _S81.zw);
    apply_lod_coverage_0(_S77.mirrored_1, _S77.pixel_2.xy);
    if((_S77.lightmap_slot_1) == u32(0))
    {
        discard;
    }
    var _S82 : vec4<f32> = half_receiver_0(_S77.world_position_1, sampled_0.surface_0.geometric_normal_0, _S77.pixel_2.xyz);
    var _S83 : pixelOutput_0 = pixelOutput_0( _S82 );
    return _S83;
}
