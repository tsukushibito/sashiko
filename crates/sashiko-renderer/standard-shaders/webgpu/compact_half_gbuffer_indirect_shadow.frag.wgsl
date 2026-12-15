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

@binding(6) @group(2) var surface_aux_0 : texture_2d<f32>;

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

fn vt_word_0( atlas_0 : texture_2d<f32>,  dims_0 : vec2<u32>,  word_0 : u32,  kind_0 : u32) -> u32
{
    var _S4 : bool;
    if(kind_0 >= u32(3))
    {
        _S4 = kind_0 <= u32(5);
    }
    else
    {
        _S4 = false;
    }
    var edge_0 : u32;
    if(_S4)
    {
        edge_0 = u32(4);
    }
    else
    {
        edge_0 = u32(1);
    }
    var _S5 : u32 = word_0 * edge_0;
    var _S6 : u32 = dims_0.x;
    var _S7 : u32 = _S5 / _S6;
    var _S8 : u32 = dims_0.y;
    var _S9 : u32 = min((_S7 + u32(1)) * edge_0, _S8);
    var _S10 : u32 = _S5 % _S6;
    var _S11 : vec3<i32> = vec3<i32>(i32(_S10), i32(_S8 - _S9), i32(0));
    var v_0 : vec4<f32> = (textureLoad((atlas_0), ((_S11)).xy, ((_S11)).z));
    if(kind_0 == u32(6))
    {
        return u32(clamp(v_0.x, 0.0f, 65535.0f));
    }
    var c_0 : vec3<f32> = saturate(v_0.xyz);
    if(kind_0 == u32(2))
    {
        _S4 = true;
    }
    else
    {
        _S4 = kind_0 == u32(4);
    }
    var c_1 : vec3<f32>;
    if(_S4)
    {
        c_1 = mix(c_0 * vec3<f32>(12.92000007629394531f), vec3<f32>(1.0549999475479126f) * pow(c_0, vec3<f32>(0.4166666567325592f)) - vec3<f32>(0.05499999970197678f), step(vec3<f32>(0.00313080009073019f), c_0));
    }
    else
    {
        c_1 = c_0;
    }
    if(kind_0 == u32(3))
    {
        _S4 = true;
    }
    else
    {
        _S4 = kind_0 == u32(4);
    }
    if(_S4)
    {
        var _S12 : vec3<u32> = vec3<u32>(round(c_1 * vec3<f32>(31.0f, 63.0f, 31.0f)));
        return ((((((_S12.x) << (u32(11)))) | ((((_S12.y) << (u32(5))))))) | ((_S12.z)));
    }
    var _S13 : vec2<u32> = vec2<u32>(round(c_1.xy * vec2<f32>(255.0f)));
    return ((_S13.x) | ((((_S13.y) << (u32(8))))));
}

fn vt_position_0( atlas_1 : texture_2d<f32>,  dims_1 : vec2<u32>,  tag_0 : u32,  directory_0 : u32,  uv_0 : vec2<f32>,  dx_0 : vec2<f32>,  dy_0 : vec2<f32>) -> vec2<f32>
{
    var kind_1 : u32 = (tag_0 & (u32(7)));
    var _S14 : u32 = vt_word_0(atlas_1, dims_1, directory_0, kind_1);
    var _S15 : u32 = vt_word_0(atlas_1, dims_1, directory_0 + u32(1), kind_1);
    var _S16 : vec2<u32> = vec2<u32>(u32(1));
    var pixels_0 : vec2<u32> = max(vec2<u32>(_S14, _S15), _S16);
    var _S17 : vec2<f32> = vec2<f32>(pixels_0);
    var _S18 : vec2<f32> = dx_0 * _S17;
    var _S19 : vec2<f32> = dy_0 * _S17;
    var _S20 : u32 = u32(clamp(0.5f * log2(max(1.0f, max(dot(_S18, _S18), dot(_S19, _S19)))), 0.0f, 10.0f));
    var _S21 : u32 = (tag_0 & (u32(8)));
    var _S22 : f32;
    if(_S21 != u32(0))
    {
        _S22 = fract(uv_0.x);
    }
    else
    {
        _S22 = saturate(uv_0.x);
    }
    var _S23 : u32 = (tag_0 & (u32(16)));
    var _S24 : f32;
    if(_S23 != u32(0))
    {
        _S24 = fract(uv_0.y);
    }
    else
    {
        _S24 = saturate(uv_0.y);
    }
    var unit_0 : vec2<f32> = vec2<f32>(_S22, _S24);
    var _S25 : vec2<u32> = vec2<u32>(u32(120));
    var _S26 : vec2<u32> = (pixels_0 + vec2<u32>(u32(119))) / _S25;
    var _S27 : vec2<u32> = vec2<u32>(u32(1));
    var _S28 : vec2<u32> = min(vec2<u32>(unit_0 * _S17), pixels_0 - _S27) / _S25;
    var _S29 : u32 = directory_0 + u32(2);
    var tiles_0 : vec2<u32> = _S26;
    var mip_0 : u32 = u32(0);
    var start_0 : u32 = _S29;
    for(;;)
    {
        if(mip_0 <= u32(10))
        {
        }
        else
        {
            break;
        }
        var root_0 : bool = (all((tiles_0 == _S27)));
        var _S30 : bool;
        if(mip_0 >= _S20)
        {
            _S30 = true;
        }
        else
        {
            _S30 = root_0;
        }
        if(_S30)
        {
            var size_0 : vec2<u32> = max((pixels_0 >> (vec2<u32>(mip_0))), _S16);
            var pos_0 : vec2<f32> = unit_0 * vec2<f32>(size_0);
            var tile_0 : vec2<u32> = (_S28 >> (vec2<u32>(mip_0)));
            var _S31 : bool;
            if(root_0)
            {
                _S31 = kind_1 != u32(6);
            }
            else
            {
                _S31 = false;
            }
            var entry_0 : u32;
            if(_S31)
            {
                entry_0 = u32(1);
            }
            else
            {
                var _S32 : u32 = vt_word_0(atlas_1, dims_1, start_0 + tile_0.y * tiles_0.x + tile_0.x, kind_1);
                entry_0 = _S32;
            }
            if(entry_0 != u32(0))
            {
                var _S33 : u32 = max(dims_1.x / u32(128), u32(1));
                var _S34 : u32 = entry_0 - u32(1);
                var _S35 : u32 = _S34 % _S33;
                var _S36 : u32 = _S34 / _S33;
                var origin_0 : vec2<u32> = vec2<u32>(_S35, _S36) * vec2<u32>(u32(128));
                if(kind_1 != u32(6))
                {
                    if(_S21 == u32(0))
                    {
                        pos_0[i32(0)] = clamp(pos_0.x, 0.5f, f32(size_0.x) - 0.5f);
                    }
                    if(_S23 == u32(0))
                    {
                        pos_0[i32(1)] = clamp(pos_0.y, 0.5f, f32(size_0.y) - 0.5f);
                    }
                }
                return vec2<f32>(origin_0 + vec2<u32>(u32(4))) + pos_0 - vec2<f32>(tile_0 * _S25);
            }
        }
        var start_1 : u32 = start_0 + tiles_0.x * tiles_0.y;
        var _S37 : vec2<u32> = ((tiles_0 + _S27) >> (_S27));
        var mip_1 : u32 = mip_0 + u32(1);
        tiles_0 = _S37;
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
    var _S38 : u32 = dims_2[i32(0)];
    var _S39 : u32 = dims_2[i32(1)];
    {var dim = textureDimensions((tex_0));((_S38)) = dim.x;((_S39)) = dim.y;};
    dims_2[i32(0)] = _S38;
    dims_2[i32(1)] = _S39;
    var _S40 : vec2<f32> = vt_position_0(tex_0, dims_2, tag_1, u32(0), uv_1, dx_1, dy_1);
    return (textureSampleLevel((tex_0), (state_0), (_S40 / vec2<f32>(dims_2)), (0.0f)));
}

fn rcp_0( x_1 : f32) -> f32
{
    return 1.0f / x_1;
}

fn sample_terrain_0( uv_2 : vec2<f32>,  dx_2 : vec2<f32>,  dy_2 : vec2<f32>,  albedo_0 : ptr<function, vec3<f32>>,  normal_0 : ptr<function, vec3<f32>>,  roughness_0 : ptr<function, f32>)
{
    var local_0 : vec2<f32> = uv_2 * material_0.base_factor_0.xy + material_0.base_factor_0.zw;
    var edge_1 : vec2<f32> = min(local_0, vec2<f32>(1.0f) - local_0) - material_0.metallic_roughness_occlusion_cutoff_0.xx;
    var footprint_0 : vec2<f32> = max(abs(dx_2), abs(dy_2)) * material_0.base_factor_0.xy;
    const _S41 : vec2<f32> = vec2<f32>(1.0f, 0.5f);
    var a_0 : vec2<f32> = local_0 * _S41;
    var b_0 : vec2<f32> = (uv_2 * material_0.emissive_normal_scale_0.xy + material_0.emissive_normal_scale_0.zw) * _S41;
    var _S42 : vec4<f32> = vec4<f32>((saturate(min(edge_1.x, edge_1.y) * 48.0f) * saturate(2.0f - max(footprint_0.x, footprint_0.y) * material_0.metallic_roughness_occlusion_cutoff_0.z)));
    var low_0 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0), (0.0f))), _S42);
    if((((material_0.flags_0.z) & (u32(255)))) == u32(4))
    {
        (*albedo_0) = low_0.xyz;
        (*normal_0) = vec3<f32>(0.0f, 0.0f, 1.0f);
        (*roughness_0) = 1.0f;
        return;
    }
    const next_0 : vec2<f32> = vec2<f32>(0.0f, 0.5f);
    var _S43 : vec4<f32> = mix((textureSampleLevel((emissive_image_0), (emissive_sampler_0), (b_0 + next_0), (0.0f))), (textureSampleLevel((orm_image_0), (orm_sampler_0), (a_0 + next_0), (0.0f))), _S42);
    const tile_1 : vec2<f32> = vec2<f32>(0.25f, 0.5f);
    var scale_0 : vec2<f32> = tile_1 * vec2<f32>(0.9375f);
    var _S44 : vec2<f32> = fract(uv_2) * scale_0 + tile_1 * vec2<f32>(0.03125f);
    var _S45 : vec3<f32> = vec3<f32>(0.0f);
    (*albedo_0) = _S45;
    (*normal_0) = _S45;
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
            w_0 = _S43[(i_0 & (u32(3)))];
        }
        if(w_0 > 0.0f)
        {
            var coord_0 : vec2<f32> = _S44 + vec2<f32>(f32((i_0 & (u32(3)))), f32((i_0 >> (u32(2))))) * tile_1;
            var _S46 : vec2<f32> = dx_2 * scale_0;
            var _S47 : vec2<f32> = dy_2 * scale_0;
            var packed_0 : vec4<f32> = (textureSampleGrad((normal_image_0), (normal_sampler_0), (coord_0), (_S46), (_S47)));
            (*albedo_0) = (*albedo_0) + vec3<f32>(w_0) * (textureSampleGrad((base_image_0), (material_sampler_0), (coord_0), (_S46), (_S47))).xyz;
            (*normal_0) = (*normal_0) + vec3<f32>(w_0) * (packed_0.xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f));
            (*roughness_0) = (*roughness_0) + w_0 * packed_0.w;
            total_0 = total_0 + w_0;
        }
        i_0 = i_0 + u32(1);
    }
    var inv_0 : f32 = rcp_0(max(total_0, 0.00009999999747379f));
    var _S48 : vec3<f32> = vec3<f32>(inv_0);
    (*albedo_0) = (*albedo_0) * _S48;
    (*normal_0) = (*normal_0) * _S48;
    (*roughness_0) = saturate((*roughness_0) * inv_0);
    return;
}

fn rsqrt_0( x_2 : f32) -> f32
{
    return 1.0f / sqrt(x_2);
}

fn unit_or_0( value_0 : vec3<f32>,  fallback_0 : vec3<f32>) -> vec3<f32>
{
    var squared_0 : f32 = dot(value_0, value_0);
    var _S49 : vec3<f32>;
    if(squared_0 > 9.99999968265522539e-21f)
    {
        _S49 = value_0 * vec3<f32>(rsqrt_0(squared_0));
    }
    else
    {
        _S49 = fallback_0;
    }
    return _S49;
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
    var dx_3 : vec2<f32> = dpdx(texcoord_0);
    var dy_3 : vec2<f32> = dpdy(texcoord_0);
    var _S50 : bool;
    if(!front_facing_0)
    {
        _S50 = (material_0.flags_0.y) == u32(0);
    }
    else
    {
        _S50 = false;
    }
    if(_S50)
    {
        discard;
    }
    var _S51 : vec4<f32> = vec4<f32>(1.0f);
    var base_0 : vec4<f32>;
    if((((material_0.flags_0.z) & (u32(255)))) < u32(3))
    {
        var _S52 : vec4<f32> = material_0.base_factor_0;
        var _S53 : vec4<f32> = material_texel_0(base_image_0, material_sampler_0, ((material_0.flags_0.z) >> (u32(8))), texcoord_0, dx_3, dy_3);
        base_0 = _S52 * _S53;
    }
    else
    {
        base_0 = _S51;
    }
    var alpha_0 : f32 = clamp(base_0.w, 0.0f, 1.0f);
    var alpha_mode_0 : u32 = material_0.flags_0.x;
    if(alpha_mode_0 == u32(1))
    {
        _S50 = alpha_0 < (material_0.metallic_roughness_occlusion_cutoff_0.w);
    }
    else
    {
        _S50 = false;
    }
    if(_S50)
    {
        _S50 = true;
    }
    else
    {
        if(alpha_mode_0 == u32(2))
        {
            _S50 = alpha_0 <= 0.0f;
        }
        else
        {
            _S50 = false;
        }
    }
    if(_S50)
    {
        discard;
    }
    var result_0 : MaterialSample_0;
    var _S54 : f32;
    if(alpha_mode_0 == u32(2))
    {
        _S54 = alpha_0;
    }
    else
    {
        _S54 = 1.0f;
    }
    result_0.output_alpha_0 = _S54;
    var mapped_0 : vec3<f32>;
    if((((material_0.flags_0.z) & (u32(255)))) >= u32(3))
    {
        var _S55 : vec3<f32> = result_0.surface_0.base_color_0;
        var _S56 : f32 = result_0.surface_0.roughness_1;
        sample_terrain_0(texcoord_0, dx_3, dy_3, &(_S55), &(mapped_0), &(_S56));
        result_0.surface_0.base_color_0 = _S55;
        result_0.surface_0.roughness_1 = _S56;
        var _S57 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.metallic_roughness_occlusion_cutoff_0.y);
        mapped_0.x = _S57.x;
        mapped_0.y = _S57.y;
        result_0.surface_0.metallic_0 = 0.0f;
        result_0.surface_0.occlusion_0 = 1.0f;
        result_0.surface_0.emissive_0 = vec3<f32>(0.0f);
    }
    else
    {
        result_0.surface_0.base_color_0 = base_0.xyz;
        var _S58 : vec4<f32> = material_texel_0(orm_image_0, orm_sampler_0, ((material_0.flags_0.z) >> (u32(18))), texcoord_0, dx_3, dy_3);
        var orm_0 : vec3<f32> = _S58.xyz;
        result_0.surface_0.metallic_0 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.x * orm_0.z, 0.0f, 1.0f);
        result_0.surface_0.roughness_1 = clamp(material_0.metallic_roughness_occlusion_cutoff_0.y * orm_0.y, 0.0f, 1.0f);
        result_0.surface_0.occlusion_0 = mix(1.0f, orm_0.x, clamp(material_0.metallic_roughness_occlusion_cutoff_0.z, 0.0f, 1.0f));
        var _S59 : vec4<f32> = material_texel_0(normal_image_0, normal_sampler_0, ((material_0.flags_0.z) >> (u32(13))), texcoord_0, dx_3, dy_3);
        mapped_0 = _S59.xyz * vec3<f32>(2.0f) - vec3<f32>(1.0f);
        if((((material_0.flags_0.z) & (u32(255)))) != u32(0))
        {
            if((((material_0.flags_0.z) & (u32(255)))) == u32(2))
            {
                mapped_0[i32(1)] = - mapped_0.y;
            }
            mapped_0[i32(2)] = sqrt(saturate(1.0f - dot(mapped_0.xy, mapped_0.xy)));
        }
        var _S60 : vec2<f32> = mapped_0.xy * vec2<f32>(material_0.emissive_normal_scale_0.w);
        mapped_0.x = _S60.x;
        mapped_0.y = _S60.y;
        var _S61 : vec3<f32> = material_0.emissive_normal_scale_0.xyz;
        var _S62 : vec4<f32> = material_texel_0(emissive_image_0, emissive_sampler_0, ((material_0.flags_0.z) >> (u32(23))), texcoord_0, dx_3, dy_3);
        result_0.surface_0.emissive_0 = _S61 * _S62.xyz;
    }
    result_0.surface_0.diffuse_model_0 = ((material_0.flags_0.w) & (u32(3)));
    if((((material_0.flags_0.w) & (u32(4)))) != u32(0))
    {
        _S54 = f32(((material_0.flags_0.w) >> (u32(8)))) / 65535.0f;
    }
    else
    {
        _S54 = result_0.surface_0.roughness_1;
    }
    result_0.surface_0.diffuse_roughness_0 = _S54;
    const _S63 : vec3<f32> = vec3<f32>(0.0f, 0.0f, 1.0f);
    var n_0 : vec3<f32> = unit_or_0(world_normal_0, _S63);
    var _S64 : vec3<f32>;
    if(front_facing_0)
    {
        _S64 = n_0;
    }
    else
    {
        _S64 = (vec3<f32>(0) - n_0);
    }
    result_0.surface_0.geometric_normal_0 = _S64;
    var _S65 : vec3<f32> = world_tangent_0.xyz;
    var _S66 : vec3<f32> = _S65 - n_0 * vec3<f32>(dot(n_0, _S65));
    if((abs(n_0.z)) < 0.89999997615814209f)
    {
        _S64 = unit_or_0(cross(_S63, n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    else
    {
        _S64 = unit_or_0(cross(vec3<f32>(0.0f, 1.0f, 0.0f), n_0), vec3<f32>(1.0f, 0.0f, 0.0f));
    }
    var t_0 : vec3<f32> = unit_or_0(_S66, _S64);
    var _S67 : vec3<f32> = cross(n_0, t_0);
    if((world_tangent_0.w) < 0.0f)
    {
        _S54 = -1.0f;
    }
    else
    {
        _S54 = 1.0f;
    }
    var n_1 : vec3<f32> = unit_or_0(t_0 * vec3<f32>(mapped_0.x) + _S67 * vec3<f32>(_S54) * vec3<f32>(mapped_0.y) + n_0 * vec3<f32>(mapped_0.z), n_0);
    if(front_facing_0)
    {
        _S64 = n_1;
    }
    else
    {
        _S64 = (vec3<f32>(0) - n_1);
    }
    result_0.surface_0.normal_1 = _S64;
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
    var _S68 : u32 = min(index_0, width_0 * height_0 - u32(1));
    var _S69 : u32 = _S68 % width_0;
    var _S70 : i32 = i32(_S69);
    var _S71 : u32 = _S68 / width_0;
    var _S72 : vec3<i32> = vec3<i32>(_S70, i32(_S71), i32(0));
    var _S73 : vec4<u32> = vec4<u32>(round(saturate((textureLoad((surface_aux_0), ((_S72)).xy, ((_S72)).z))) * vec4<f32>(255.0f)));
    return ((((((_S73.x) | ((((_S73.y) << (u32(8))))))) | ((((_S73.z) << (u32(16))))))) | ((((_S73.w) << (u32(24))))));
}

fn surface_table_0( texel_0 : u32,  dims_3 : vec2<u32>) -> vec4<f32>
{
    var i_1 : u32 = u32(4) * texel_0;
    var _S74 : u32 = surface_word_0(i_1);
    var _S75 : f32 = f32(_S74);
    var _S76 : u32 = surface_word_0(i_1 + u32(1));
    var _S77 : f32 = f32(_S76);
    var _S78 : u32 = surface_word_0(i_1 + u32(2));
    var _S79 : f32 = f32(_S78);
    var _S80 : u32 = surface_word_0(i_1 + u32(3));
    return vec4<f32>(_S75, _S77, _S79, f32(_S80));
}

fn probe_index_0( value_1 : f32,  maximum_0 : u32) -> u32
{
    var _S81 : f32;
    if(value_1 >= 0.0f)
    {
        _S81 = min(value_1, f32(maximum_0));
    }
    else
    {
        _S81 = 0.0f;
    }
    return u32(_S81);
}

fn baked_blend_0() -> f32
{
    return saturate(camera_0.shadow_bias_0.w - 1.0f - 2.0f * f32(baked_debug_0()));
}

fn probe_load_0( index_1 : u32,  dims_4 : vec2<u32>) -> vec4<f32>
{
    var _S82 : u32 = dims_4.x;
    var _S83 : u32 = min(index_1, _S82 * dims_4.y - u32(1));
    var _S84 : u32 = _S83 % _S82;
    var _S85 : i32 = i32(_S84);
    var _S86 : u32 = _S83 / _S82;
    var _S87 : vec3<i32> = vec3<i32>(_S85, i32(_S86), i32(0));
    return (textureLoad((irradiance_image_0), ((_S87)).xy, ((_S87)).z));
}

fn surface_sky_mask_0( at_0 : u32,  dims_5 : vec2<u32>,  header_0 : u32) -> u32
{
    var _S88 : u32 = dims_5.x;
    var _S89 : u32 = min(at_0, _S88 * dims_5.y - u32(1));
    var _S90 : u32 = _S89 % _S88;
    var _S91 : u32 = _S89 / _S88;
    var descriptor_0 : u32 = surface_word_0(u32(4) * header_0 + (((_S91 >> (u32(3)))) * (((_S88 + u32(7)) >> (u32(3)))) + ((_S90 >> (u32(3))))));
    var bits_0 : u32 = (descriptor_0 >> (u32(28)));
    if(bits_0 == u32(15))
    {
        return (descriptor_0 & (u32(16777215)));
    }
    var body_0 : u32 = (descriptor_0 & (u32(268435455)));
    var local_1 : u32 = ((_S91 & (u32(7)))) * u32(8) + ((_S90 & (u32(7))));
    if(bits_0 == u32(0))
    {
        var bit_0 : u32 = u32(24) * local_1;
        var first_0 : u32 = body_0 + bit_0 / u32(32);
        var shift_0 : u32 = bit_0 % u32(32);
        var _S92 : u32 = surface_word_0(first_0);
        var mask_0 : u32 = (_S92 >> (shift_0));
        var mask_1 : u32;
        if(shift_0 > u32(8))
        {
            var _S93 : u32 = surface_word_0(first_0 + u32(1));
            mask_1 = (mask_0 | (((_S93 << ((u32(32) - shift_0))))));
        }
        else
        {
            mask_1 = mask_0;
        }
        return (mask_1 & (u32(16777215)));
    }
    var _S94 : bool;
    if(bits_0 != u32(1))
    {
        _S94 = bits_0 != u32(2);
    }
    else
    {
        _S94 = false;
    }
    if(_S94)
    {
        _S94 = bits_0 != u32(4);
    }
    else
    {
        _S94 = false;
    }
    if(_S94)
    {
        return u32(0);
    }
    var colors_0 : u32 = (u32(1) << (bits_0));
    var bit_1 : u32 = bits_0 * local_1;
    var indices_0 : u32 = surface_word_0(body_0 + colors_0 + bit_1 / u32(32));
    var _S95 : u32 = surface_word_0(body_0 + ((((indices_0 >> ((bit_1 % u32(32))))) & ((colors_0 - u32(1))))));
    return (_S95 & (u32(16777215)));
}

fn surface_texel_0( index_2 : u32,  dims_6 : vec2<u32>,  keys_0 : u32,  phase_0 : f32,  start_2 : u32) -> vec4<f32>
{
    var at_1 : u32 = start_2 + index_2 * keys_0 + u32(phase_0);
    var _S96 : vec4<f32> = probe_load_0(at_1, dims_6);
    var value_2 : vec4<f32> = _S96;
    var _S97 : f32 = fract(phase_0);
    if(_S97 > 0.0f)
    {
        var _S98 : vec3<f32> = value_2.xyz;
        var _S99 : vec4<f32> = probe_load_0(at_1 + u32(1), dims_6);
        var _S100 : vec3<f32> = mix(_S98, _S99.xyz, vec3<f32>(_S97));
        value_2.x = _S100.x;
        value_2.y = _S100.y;
        value_2.z = _S100.z;
    }
    var _S101 : u32 = surface_sky_mask_0(at_1, dims_6, start_2);
    value_2[i32(3)] = f32(_S101);
    return value_2;
}

fn filtered_sky_visibility_0( masks_0 : vec4<u32>,  t_1 : vec2<f32>,  reflected_0 : vec3<f32>,  normal_2 : vec3<f32>,  roughness_2 : f32) -> f32
{
    if((all((masks_0 == vec4<u32>(u32(0))))))
    {
        return 0.0f;
    }
    var _S102 : vec4<f32> = vec4<f32>(0.0f);
    var _S103 : f32 = roughness_2 * roughness_2;
    var _S104 : f32 = mix(32.0f, 1.0f, _S103);
    var _S105 : vec3<f32> = unit_or_0(mix(reflected_0, normal_2, vec3<f32>(_S103)), normal_2);
    var bit_2 : u32 = u32(0);
    var visible_0 : vec4<f32> = _S102;
    var total_1 : f32 = 0.0f;
    for(;;)
    {
        if(bit_2 < u32(24))
        {
        }
        else
        {
            break;
        }
        var _S106 : f32;
        if(((bit_2 & (u32(4)))) == u32(0))
        {
            _S106 = 1.0f;
        }
        else
        {
            _S106 = -1.0f;
        }
        var _S107 : f32;
        if(((bit_2 & (u32(2)))) == u32(0))
        {
            _S107 = 0.5f;
        }
        else
        {
            _S107 = -0.5f;
        }
        var _S108 : f32;
        if(((bit_2 & (u32(1)))) == u32(0))
        {
            _S108 = 0.5f;
        }
        else
        {
            _S108 = -0.5f;
        }
        var d_0 : vec3<f32> = vec3<f32>(_S106, _S107, _S108) * vec3<f32>(0.81649655103683472f);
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
        var w_1 : f32;
        if((dot(normal_2, d_1)) > 0.0f)
        {
            w_1 = pow(saturate(dot(_S105, d_1)), _S104);
        }
        else
        {
            w_1 = 0.0f;
        }
        var visible_1 : vec4<f32> = visible_0 + vec4<f32>((((masks_0 >> (vec4<u32>(bit_2)))) & (vec4<u32>(u32(1))))) * vec4<f32>(w_1);
        var total_2 : f32 = total_1 + w_1;
        bit_2 = bit_2 + u32(1);
        visible_0 = visible_1;
        total_1 = total_2;
    }
    var _S109 : f32 = t_1.x;
    var _S110 : f32 = 1.0f - _S109;
    var _S111 : f32 = t_1.y;
    var _S112 : f32 = 1.0f - _S111;
    return saturate(dot(visible_0, vec4<f32>(_S110 * _S112, _S109 * _S112, _S110 * _S111, _S109 * _S111)) / max(total_1, 9.99999968265522539e-21f));
}

fn shadow_texel_0( at_2 : u32,  width_1 : u32) -> vec4<f32>
{
    var _S113 : u32 = at_2 % width_1;
    var _S114 : i32 = i32(_S113);
    var _S115 : u32 = at_2 / width_1;
    var _S116 : vec3<i32> = vec3<i32>(_S114, i32(_S115), i32(0));
    return (textureLoad((shadow_table_0), ((_S116)).xy, ((_S116)).z));
}

fn oct_wrap_0( components_0 : vec2<f32>) -> vec2<f32>
{
    var _S117 : f32;
    if((components_0.x) >= 0.0f)
    {
        _S117 = 1.0f;
    }
    else
    {
        _S117 = -1.0f;
    }
    var _S118 : f32;
    if((components_0.y) >= 0.0f)
    {
        _S118 = 1.0f;
    }
    else
    {
        _S118 = -1.0f;
    }
    return (vec2<f32>(1.0f) - abs(components_0.yx)) * vec2<f32>(_S117, _S118);
}

fn oct_decode_0( oct_0 : vec2<f32>) -> vec3<f32>
{
    var _S119 : vec3<f32> = vec3<f32>(oct_0, 1.0f - abs(oct_0.x) - abs(oct_0.y));
    var direction_0 : vec3<f32> = _S119;
    if((_S119.z) < 0.0f)
    {
        var _S120 : vec2<f32> = oct_wrap_0(oct_0);
        direction_0.x = _S120.x;
        direction_0.y = _S120.y;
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
    var width_2 : u32;
    var height_1 : u32;
    {var dim = textureDimensions((shadow_table_0));((width_2)) = dim.x;((height_1)) = dim.y;};
    var texels_0 : u32 = width_2 * height_1;
    if(texels_0 < u32(260))
    {
        return 1.0f;
    }
    var _S121 : vec4<f32> = shadow_texel_0(u32(0), width_2);
    var _S122 : vec2<u32> = vec2<u32>(clamp(pixel_0 * _S121.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S123 : vec4<f32> = shadow_texel_0(u32(1) + _S122.y * u32(16) + _S122.x, width_2);
    var range_0 : vec2<f32> = _S123.xy;
    var _S124 : u32 = texels_0 * u32(4);
    var _S125 : u32 = min(u32(range_0.x), _S124);
    var _S126 : u32 = min(u32(range_0.y), _S124 - _S125);
    var occlusion_1 : f32 = 0.0f;
    var j_0 : u32 = u32(0);
    for(;;)
    {
        if(j_0 < _S126)
        {
        }
        else
        {
            break;
        }
        var word_1 : u32 = _S125 + j_0;
        var _S127 : vec4<f32> = shadow_texel_0(word_1 / u32(4), width_2);
        var _S128 : u32 = min(u32(_S127[word_1 % u32(4)]), texels_0 - u32(3));
        var a_1 : vec4<f32> = shadow_texel_0(_S128, width_2);
        var _S129 : vec4<f32> = shadow_texel_0(_S128 + u32(1), width_2);
        var _S130 : vec3<f32> = a_1.xyz;
        var segment_0 : vec3<f32> = _S129.xyz - _S130;
        var lighting_0 : vec4<f32> = shadow_texel_0(_S128 + u32(2), width_2);
        var delta_0 : vec3<f32> = _S130 + segment_0 * vec3<f32>(saturate(dot(position_0 - _S130, segment_0) / max(dot(segment_0, segment_0), 9.99999968265522539e-21f))) - position_0;
        var distance_0 : f32 = length(delta_0);
        var _S131 : f32 = a_1.w;
        var _S132 : bool;
        if(distance_0 >= (6.0f * _S131))
        {
            _S132 = true;
        }
        else
        {
            _S132 = (dot(delta_0, normal_3)) <= (- _S131);
        }
        if(_S132)
        {
            j_0 = j_0 + u32(1);
            continue;
        }
        var _S133 : f32 = max(distance_0, 1.00000001335143196e-10f);
        var axis_0 : vec3<f32> = delta_0 / vec3<f32>(_S133);
        var ratio_0 : f32 = saturate(_S131 / _S133);
        var angle_0 : f32 = asin(ratio_0);
        occlusion_1 = max(occlusion_1, (1.0f - smoothstep(4.0f, 6.0f, distance_0 / _S131)) * mix(ratio_0 * ratio_0 * saturate(dot(axis_0, normal_3)), smoothstep(0.0f, 1.0f, (angle_0 + 0.64999997615814209f - acos(clamp(dot(axis_0, lighting_0.xyz), -1.0f, 1.0f))) / (2.0f * min(angle_0, 0.64999997615814209f))) * saturate(angle_0 * angle_0 / 0.42249995470046997f), lighting_0.w));
        j_0 = j_0 + u32(1);
    }
    return 1.0f - occlusion_1;
}

fn resolve_visibility_0( position_1 : vec3<f32>,  normal_4 : vec3<f32>,  pixel_1 : vec3<f32>,  slope_0 : vec2<f32>) -> f32
{
    var w_2 : u32;
    var h_0 : u32;
    {var dim = textureDimensions((half_shadow_0));((w_2)) = dim.x;((h_0)) = dim.y;};
    var _S134 : vec2<f32> = vec2<f32>(f32(w_2), f32(h_0));
    var _S135 : vec4<f32> = shadow_texel_0(u32(0), u32(1));
    var scale_1 : vec2<f32> = _S134 / _S135.zw;
    var _S136 : vec2<f32> = pixel_1.xy;
    var _S137 : vec2<f32> = vec2<f32>(0.5f);
    var _S138 : vec2<f32> = _S136 * scale_1 - _S137;
    var tw_0 : u32;
    var th_0 : u32;
    {var dim = textureDimensions((shadow_table_0));((tw_0)) = dim.x;((th_0)) = dim.y;};
    var _S139 : vec4<f32> = shadow_texel_0(u32(0), tw_0);
    var _S140 : vec2<u32> = vec2<u32>(clamp(_S136 * _S139.xy, vec2<f32>(0.0f), vec2<f32>(15.0f)));
    var _S141 : u32 = u32(1) + _S140.y * u32(16) + _S140.x;
    var _S142 : bool;
    if(_S141 >= (tw_0 * th_0))
    {
        _S142 = true;
    }
    else
    {
        var _S143 : vec4<f32> = shadow_texel_0(_S141, tw_0);
        _S142 = (_S143.y) == 0.0f;
    }
    if(_S142)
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
            var texel_1 : vec2<i32> = clamp(vec2<i32>(floor(_S138)) + vec2<i32>(x_3, y_0), vec2<i32>(i32(0), i32(0)), vec2<i32>(i32(w_2 - u32(1)), i32(h_0 - u32(1))));
            var _S144 : vec3<i32> = vec3<i32>(texel_1, i32(0));
            var sample_0 : vec4<f32> = (textureLoad((half_shadow_0), ((_S144)).xy, ((_S144)).z));
            var z_0 : f32 = (sample_0.y + sample_0.z) / 1024.0f;
            var projected_0 : f32 = pixel_1.z + dot((vec2<f32>(texel_1) + _S137) / scale_1 - _S136, slope_0);
            var _S145 : f32 = sample_0.w;
            if(_S145 == 0.0f)
            {
                _S142 = true;
            }
            else
            {
                _S142 = (abs(z_0 - projected_0)) > 9.99999997475242708e-07f;
            }
            var _S146 : bool;
            if(_S142)
            {
                _S146 = true;
            }
            else
            {
                _S146 = (dot(normal_4, unpack_geometric_normal_0(_S145))) < 0.98000001907348633f;
            }
            if(_S146)
            {
                x_3 = x_3 + i32(1);
                continue;
            }
            var _S147 : vec2<f32> = fract(_S138);
            var weights_0 : vec2<f32> = mix(vec2<f32>(1.0f) - _S147, _S147, vec2<f32>(f32(x_3), f32(y_0)));
            var weight_0 : f32 = weights_0.x * weights_0.y;
            var _S148 : f32 = sample_0.x;
            var visibility_2 : f32 = visibility_1 + _S148 * weight_0;
            var total_5 : f32 = total_4 + weight_0;
            var _S149 : f32 = max(highest_1, _S148);
            lowest_1 = min(lowest_1, _S148);
            highest_1 = _S149;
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
        _S142 = (highest_0 - lowest_0) < 0.10000000149011612f;
    }
    else
    {
        _S142 = false;
    }
    if(_S142)
    {
        return visibility_0 / total_3;
    }
    var _S150 : f32 = indirect_visibility_0(position_1, normal_4, _S136);
    return _S150;
}

fn apply_lightmap_0( s_0 : ptr<function, Surface_0>,  slot_0 : u32,  front_0 : bool,  uv_3 : vec2<f32>,  grad_0 : vec4<f32>,  position_2 : vec3<f32>,  pixel_2 : vec3<f32>,  depth_slope_0 : vec2<f32>)
{
    (*s_0).lightmapped_reflection_0 = false;
    (*s_0).sky_visibility_0 = 1.0f;
    var _S151 : u32 = baked_debug_0();
    if(_S151 > u32(0))
    {
        (*s_0).occlusion_0 = 1.0f;
        (*s_0).emissive_0 = vec3<f32>(0.0f);
    }
    var _S152 : bool;
    if(slot_0 == u32(0))
    {
        _S152 = true;
    }
    else
    {
        _S152 = (camera_0.shadow_bias_0.w) == 0.0f;
    }
    if(_S152)
    {
        _S152 = true;
    }
    else
    {
        _S152 = (camera_0.shadow_bias_0.w) >= 16.0f;
    }
    if(_S152)
    {
        return;
    }
    var dims_7 : vec2<u32>;
    var _S153 : u32 = dims_7[i32(0)];
    var _S154 : u32 = dims_7[i32(1)];
    {var dim = textureDimensions((irradiance_image_0));((_S153)) = dim.x;((_S154)) = dim.y;};
    dims_7[i32(0)] = _S153;
    dims_7[i32(1)] = _S154;
    var last_0 : u32 = dims_7.x * dims_7.y - u32(1);
    var _S155 : vec4<f32> = surface_table_0(u32(0), dims_7);
    var header_1 : vec4<f32> = _S155;
    if(slot_0 > (probe_index_0(_S155.x, last_0 / u32(2))))
    {
        return;
    }
    var keys_1 : u32 = clamp(probe_index_0(header_1.y, u32(16)), u32(1), u32(16));
    var start_3 : u32 = probe_index_0(header_1.z, last_0);
    var _S156 : u32 = u32(2) * slot_0;
    var rect_0 : vec4<f32> = surface_table_0(_S156 - u32(1), dims_7);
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
    var _S157 : vec4<f32> = surface_table_0(_S156, dims_7);
    var coord_1 : vec2<f32> = saturate(uv_3) * clamp(_S157.xy, vec2<f32>(1.0f), vec2<f32>(2048.0f)) - vec2<f32>(0.5f);
    var _S158 : vec2<i32> = vec2<i32>(floor(coord_1));
    var i_2 : u32 = u32(i32(origin_1) + _S158.x + _S158.y * i32(pitch_0));
    if((camera_0.shadow_bias_0.w) < 0.0f)
    {
        blend_0 = saturate(-1.0f - camera_0.shadow_bias_0.w);
    }
    else
    {
        blend_0 = baked_blend_0();
    }
    var phase_1 : f32 = blend_0 * f32(keys_1 - u32(1));
    var p00_0 : vec4<f32> = surface_texel_0(i_2, dims_7, keys_1, phase_1, start_3);
    var p10_0 : vec4<f32> = surface_texel_0(i_2 + u32(1), dims_7, keys_1, phase_1, start_3);
    var _S159 : u32 = i_2 + pitch_0;
    var p01_0 : vec4<f32> = surface_texel_0(_S159, dims_7, keys_1, phase_1, start_3);
    var p11_0 : vec4<f32> = surface_texel_0(_S159 + u32(1), dims_7, keys_1, phase_1, start_3);
    var t_2 : vec2<f32> = fract(coord_1);
    var _S160 : vec3<f32> = vec3<f32>(t_2.x);
    var flags_2 : u32 = u32(header_1.w);
    var irradiance_0 : vec3<f32> = mix(mix(p00_0.xyz, p10_0.xyz, _S160), mix(p01_0.xyz, p11_0.xyz, _S160), vec3<f32>(t_2.y)) * vec3<f32>((bitcast<f32>((((u32(127) + ((flags_2 >> (u32(2))))) << (u32(23)))))));
    header_1[i32(3)] = f32((flags_2 & (u32(3))));
    if((header_1.w) == 2.0f)
    {
        _S152 = true;
    }
    else
    {
        _S152 = (header_1.w) == 3.0f;
    }
    var view_0 : vec3<f32>;
    if(_S152)
    {
        var _S161 : vec4<u32> = vec4<u32>(clamp(vec4<f32>(p00_0.w, p10_0.w, p01_0.w, p11_0.w), vec4<f32>(0.0f), vec4<f32>(1.6777215e+07f)));
        if((camera_0.light_color_0.w) > 0.0f)
        {
            view_0 = (vec3<f32>(0) - camera_0.camera_forward_blend_0.xyz);
        }
        else
        {
            view_0 = camera_0.eye_0.xyz - position_2;
        }
        (*s_0).sky_visibility_0 = filtered_sky_visibility_0(_S161, t_2, reflect((vec3<f32>(0) - unit_or_0(view_0, (*s_0).normal_1)), (*s_0).normal_1), (*s_0).geometric_normal_0, (*s_0).roughness_1);
    }
    var _S162 : f32 = resolve_visibility_0(position_2, (*s_0).geometric_normal_0, pixel_2, depth_slope_0);
    var irradiance_1 : vec3<f32> = irradiance_0 * vec3<f32>(_S162);
    if((material_0.metallic_roughness_occlusion_cutoff_0.z) == 0.0f)
    {
        _S152 = (all(((material_0.emissive_normal_scale_0.xyz) == vec3<f32>(0.0f))));
    }
    else
    {
        _S152 = false;
    }
    if(_S152)
    {
        if((header_1.w) == 1.0f)
        {
            _S152 = true;
        }
        else
        {
            _S152 = (header_1.w) == 3.0f;
        }
    }
    else
    {
        _S152 = false;
    }
    if(_S152)
    {
        _S152 = _S151 == u32(0);
    }
    else
    {
        _S152 = false;
    }
    if(_S152)
    {
        _S152 = (abs(camera_0.environment_0.w)) >= 2.0f;
    }
    else
    {
        _S152 = false;
    }
    if(_S152)
    {
        _S152 = ((*s_0).roughness_1) > 0.25f;
    }
    else
    {
        _S152 = false;
    }
    (*s_0).lightmapped_reflection_0 = _S152;
    if(_S152)
    {
        (*s_0).emissive_0 = irradiance_1 / vec3<f32>(3.14159274101257324f);
    }
    else
    {
        if(_S151 == u32(0))
        {
            (*s_0).emissive_0 = (*s_0).emissive_0 + irradiance_1 * (*s_0).base_color_0 * vec3<f32>((1.0f - (*s_0).metallic_0)) * vec3<f32>((*s_0).occlusion_0) / vec3<f32>(3.14159274101257324f);
        }
        else
        {
            if(_S151 == u32(1))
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

fn oct_encode_0( direction_1 : vec3<f32>) -> vec2<f32>
{
    var _S163 : f32 = direction_1.z;
    var oct_1 : vec2<f32> = direction_1.xy / vec2<f32>(max(abs(direction_1.x) + abs(direction_1.y) + abs(_S163), 9.99999968265522539e-21f));
    var _S164 : vec2<f32>;
    if(_S163 >= 0.0f)
    {
        _S164 = oct_1;
    }
    else
    {
        _S164 = oct_wrap_0(oct_1);
    }
    return _S164;
}

fn isnan_1( x_4 : vec2<f32>) -> vec2<bool>
{
    var result_1 : vec2<bool>;
    var i_3 : i32 = i32(0);
    for(;;)
    {
        if(i_3 < i32(2))
        {
        }
        else
        {
            break;
        }
        result_1[i_3] = isnan_0(x_4[i_3]);
        i_3 = i_3 + i32(1);
    }
    return result_1;
}

fn pack_geometric_normal_0( direction_2 : vec3<f32>) -> f32
{
    var _S165 : vec2<f32> = vec2<f32>(0.5f);
    var encoded_1 : vec2<f32> = oct_encode_0(direction_2) * _S165 + _S165;
    var encoded_2 : vec2<f32>;
    if((any((isnan_1(encoded_1)))))
    {
        encoded_2 = vec2<f32>(0.5f);
    }
    else
    {
        encoded_2 = encoded_1;
    }
    var _S166 : vec2<u32> = vec2<u32>(round(clamp(encoded_2, vec2<f32>(0.0f), vec2<f32>(1.0f)) * vec2<f32>(127.0f)));
    return (unpack2x16float((u32(1024) + _S166.x + (((_S166.y) << (u32(7)))))).x);
}

fn scene_gain_0( projection_gain_0 : f32) -> f32
{
    var _S167 : f32;
    if(projection_gain_0 == 0.0f)
    {
        _S167 = 1.0f;
    }
    else
    {
        _S167 = abs(projection_gain_0);
    }
    return _S167;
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
fn main( _S168 : pixelInput_0, @builtin(position) pixel_3 : vec4<f32>, @builtin(front_facing) front_facing_1 : bool) -> GBuffer_0
{
    var _S169 : f32 = pixel_3.z;
    var depth_slope_1 : vec2<f32> = vec2<f32>(dpdx(_S169), dpdy(_S169));
    var lightmap_grad_0 : vec4<f32> = vec4<f32>(dpdx(_S168.lightmap_uv_0), dpdy(_S168.lightmap_uv_0));
    var _S170 : MaterialSample_0 = sample_material_0(_S168.world_normal_1, _S168.world_tangent_1, _S168.texcoord_1, front_facing_1);
    var surface_1 : Surface_0 = _S170.surface_0;
    apply_lightmap_0(&(surface_1), _S168.lightmap_slot_0, front_facing_1, _S168.lightmap_uv_0, lightmap_grad_0, _S168.world_position_0, pixel_3.xyz, depth_slope_1);
    var result_2 : GBuffer_0;
    result_2.base_metallic_0 = vec4<f32>(surface_1.base_color_0, surface_1.metallic_0);
    result_2.normal_roughness_0 = vec4<f32>(oct_encode_0(surface_1.normal_1), surface_1.roughness_1, pack_geometric_normal_0(surface_1.geometric_normal_0));
    result_2.emissive_occlusion_0 = vec4<f32>(min(surface_1.emissive_0 * vec3<f32>(scene_gain_0(camera_0.light_color_0.w)), vec3<f32>(65504.0f)), surface_1.occlusion_0);
    var r_0 : u32 = u32(round(saturate(surface_1.diffuse_roughness_0) * 65535.0f));
    var _S171 : u32;
    if(surface_1.lightmapped_reflection_0)
    {
        _S171 = u32(128);
    }
    else
    {
        _S171 = u32(0);
    }
    result_2.diffuse_parameters_0 = vec4<f32>(f32(surface_1.diffuse_model_0), f32((r_0 & (u32(255)))), f32((r_0 >> (u32(8)))), f32(_S171 + u32(round((1.0f - surface_1.sky_visibility_0) * 127.0f)))) / vec4<f32>(255.0f);
    return result_2;
}
