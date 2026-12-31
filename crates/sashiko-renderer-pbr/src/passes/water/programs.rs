//! Complete native ABI and bounded graph reservation for the water layer.
use super::*;
use crate::core::program::{
    BindingLayout, BindingType, CompareOp, D3D12InlineConstantBinding, DepthState,
    RasterParameterLayout, RasterProgramDescriptor, SampledImageSamplerPair, ShaderStages,
    fullscreen_triangle_shaders,
};
use crate::{passes::froxel, shader_binaries::SAMPLED_FULLSCREEN};
use BindingType::*;

#[derive(Clone)]
pub struct WaterPrograms {
    pub(super) soil_extent: [u32; 2],
    pub(super) rings: ManagedRasterProgram,
    pub(super) velocity: ManagedRasterProgram,
    pub(super) surface: ManagedRasterProgram,
    pub(super) shore: ManagedRasterProgram,
    pub(super) filter: ManagedRasterProgram,
    pub(super) area: ManagedRasterProgram,
    pub(super) sky: ManagedRasterProgram,
    pub(super) range: ManagedRasterProgram,
    pub(super) resolve: ManagedRasterProgram,
    pub(super) quality: bool,
}

const SURFACE: (&str, &str) = ("water_surface.vert", "water_surface.frag");
const VELOCITY: (&str, &str) = ("water_motion.vert", "water_motion.frag");
const SHORE: (&str, &str) = ("water_shore.vert", "water_shore.frag");
const STAMP: (&str, &str) = ("water_stamp.vert", "water_stamp.frag");
const FILTER: &str = "water_prefilter.frag";
const AREA: &str = "water_area.frag";
const ENV: &str = "water_sky.frag";
const BOUNDS: &str = "water_bounds.frag";
const OPTICS: &str = "water_optics.frag";
const TEST: &str = "qa_water_optics.frag";
const FRAG: ShaderStages = ShaderStages::FRAGMENT;
const VERT: ShaderStages = ShaderStages::VERTEX;
const fn slot(
    binding: u32,
    kind: BindingType,
    min_size: u64,
    stages: ShaderStages,
) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size,
        stages,
    }
}
const fn sample(i: u32) -> BindingLayout {
    slot(i, SampledImage, 0, FRAG)
}
const fn depth(i: u32) -> BindingLayout {
    slot(i, SampledDepth, 0, FRAG)
}
const fn pair(i: u32, s: u32) -> SampledImageSamplerPair {
    SampledImageSamplerPair {
        image_group: 0,
        image_binding: i,
        sampler_group: 0,
        sampler_binding: s,
    }
}
const WRITE: DepthState = DepthState::Required {
    compare: CompareOp::LessEqual,
    write: true,
    require_load: false,
};
const LAYER: RasterProgramDescriptor = RasterProgramDescriptor {
    vertex_stride: STRIDE,
    vertex_attributes: &ATTRIBUTES,
    bindings: &[
        slot(0, Uniform, PARAMS, VERT),
        slot(1, StorageRead, LEVEL_BYTES, VERT),
    ],
    binding_bytes: &[PARAMS, LEVEL_BYTES],
    sampling_pairs: &[],
    color_outputs: &[HDR],
    depth: WRITE,
    ..SAMPLED_FULLSCREEN
};
const MOVING: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[
        slot(0, Uniform, PARAMS, VERT),
        slot(1, StorageRead, LEVEL_BYTES, VERT),
        slot(2, StorageRead, STAGE_BYTES, VERT),
    ],
    binding_bytes: &[PARAMS, LEVEL_BYTES, STAGE_BYTES],
    depth: DepthState::Required {
        compare: CompareOp::Equal,
        write: false,
        require_load: true,
    },
    ..LAYER
};
const RING: RasterProgramDescriptor = RasterProgramDescriptor {
    vertex_stride: 8,
    vertex_attributes: &[VertexAttribute {
        stream: 0,
        location: 0,
        offset: 0,
        format: VertexFormat::Float32x2,
    }],
    bindings: &[
        slot(0, Uniform, PARAMS, VERT),
        slot(1, StorageRead, IMPACT_BYTES, VERT),
    ],
    binding_bytes: &[PARAMS, IMPACT_BYTES],
    depth: DepthState::Disabled,
    blend: crate::core::program::BlendState::Additive,
    ..LAYER
};
const HORIZON: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[slot(0, Uniform, froxel::PARAM_BYTES, FRAG), sample(1)],
    binding_bytes: &[froxel::PARAM_BYTES, 0],
    sampling_pairs: &[],
    color_outputs: &[HDR],
    ..SAMPLED_FULLSCREEN
};
const REDUCE: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[slot(0, Uniform, froxel::PARAM_BYTES, FRAG), depth(1)],
    binding_bytes: &[froxel::PARAM_BYTES, 0],
    sampling_pairs: &[],
    color_outputs: &[HDR],
    ..SAMPLED_FULLSCREEN
};

const GLOSSY: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[
        slot(0, Uniform, froxel::PARAM_BYTES, FRAG),
        sample(1),
        slot(2, Sampler, 0, FRAG),
    ],
    binding_bytes: &[froxel::PARAM_BYTES, 0, 0],
    sampling_pairs: &[pair(1, 2)],
    color_outputs: &[HDR],
    parameters: RasterParameterLayout {
        size: 4,
        stages: FRAG,
    },
    ..SAMPLED_FULLSCREEN
};
const BOX_FILTER: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[sample(0), slot(1, Sampler, 0, FRAG)],
    binding_bytes: &[0, 0],
    sampling_pairs: &[pair(0, 1)],
    color_outputs: &[HDR],
    ..SAMPLED_FULLSCREEN
};

const VIEW: u64 = crate::pbr::VIEW_BYTES as u64;
const INPUTS: [BindingLayout; 26] = [
    slot(0, Uniform, froxel::PARAM_BYTES, FRAG),
    slot(1, Uniform, VIEW, FRAG),
    slot(2, Uniform, PARAMS, FRAG),
    sample(3),
    depth(4),
    sample(5),
    depth(6),
    sample(7),
    sample(8),
    sample(9),
    sample(10),
    sample(11),
    sample(12),
    depth(13),
    sample(14),
    slot(15, Sampler, 0, FRAG),
    slot(16, Sampler, 0, FRAG),
    slot(17, ComparisonSampler, 0, FRAG),
    sample(18),
    sample(19),
    sample(20),
    sample(21),
    slot(22, Sampler, 0, FRAG),
    sample(23),
    sample(24),
    sample(25),
];
const SIZES: [u64; 26] = [
    froxel::PARAM_BYTES,
    VIEW,
    PARAMS,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
];

impl WaterPrograms {
    pub fn modules() -> [&'static str; 13] {
        [
            SURFACE.0, SURFACE.1, SHORE.0, SHORE.1, ENV, BOUNDS, OPTICS, FILTER, AREA, STAMP.0,
            STAMP.1, VELOCITY.0, VELOCITY.1,
        ]
    }
    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
        quality: bool,
        soil_extent: [u32; 2],
    ) -> Result<Self, E> {
        let mut geometry = |names: (&str, &str), layout: RasterProgramDescriptor| -> Result<_, E> {
            let v = read(names.0)?;
            let f = read(names.1)?;
            let shaders = crate::shader_assets::raster(format, names, &v, &f, None, &[])?;
            // SAFETY: the reviewed terrain programs fetch three float4
            // attributes and clamp the basin index. Stamps fetch a float2
            // corner and a bounded per-instance disturbance record.
            Ok(unsafe {
                ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                    shaders,
                    ..layout
                })?
            })
        };
        let velocity = geometry(VELOCITY, MOVING)?;
        let surface = geometry(SURFACE, LAYER)?;
        let shore = geometry(
            SHORE,
            RasterProgramDescriptor {
                depth: DepthState::Disabled,
                ..LAYER
            },
        )?;
        let rings = geometry(STAMP, RING)?;
        let sky = fullscreen(format, ENV, &read(ENV)?, HORIZON)?;
        let range = fullscreen(format, BOUNDS, &read(BOUNDS)?, REDUCE)?;
        let filter = fullscreen(format, FILTER, &read(FILTER)?, GLOSSY)?;
        let area = fullscreen(format, AREA, &read(AREA)?, BOX_FILTER)?;
        let n = if quality {
            INPUTS.len()
        } else {
            INPUTS.len() - 2
        };
        let descriptor = RasterProgramDescriptor {
            bindings: &INPUTS[..n],
            binding_bytes: &SIZES[..n],
            sampling_pairs: &[
                pair(3, 15),
                pair(7, 15),
                pair(8, 15),
                pair(9, 15),
                pair(10, 16),
                pair(12, 15),
                pair(13, 17),
                pair(18, 15),
                pair(19, 15),
                pair(20, 15),
                pair(21, 22),
            ],
            color_outputs: if quality {
                &[HDR, ImageFormat::Rgba8Unorm, ImageFormat::Rgba8Unorm, HDR]
            } else {
                &[HDR, ImageFormat::Rgba8Unorm]
            },
            depth: DepthState::Required {
                compare: CompareOp::Always,
                write: true,
                require_load: false,
            },
            ..SAMPLED_FULLSCREEN
        };
        let resolve = if quality {
            #[cfg(feature = "quality-capture")]
            let shader = crate::quality::shader(format, TEST);
            #[cfg(not(feature = "quality-capture"))]
            let shader: Option<&[u8]> = None;
            fullscreen(
                format,
                TEST,
                shader.ok_or(ShaderImportError::MissingBinaries)?,
                descriptor,
            )?
        } else {
            fullscreen(format, OPTICS, &read(OPTICS)?, descriptor)?
        };
        Ok(Self {
            soil_extent,
            surface,
            velocity,
            shore,
            rings,
            filter,
            area,
            sky,
            range,
            resolve,
            quality,
        })
    }

    pub(crate) fn reserve(
        &self,
        p: &mut Preparation,
        [w, h]: [u32; 2],
        quality: bool,
    ) -> Result<(), GraphError> {
        if quality != self.quality {
            return Err(GraphError::invalid_input("water capture layout mismatch"));
        }
        Meshes::reserve_imports(p, 1)?;
        p.add_graph_requirements(GraphRequirements::imports(LAND, 1, 2)?)?;
        for key in [CHART, RELIEF] {
            p.add_graph_requirements(GraphRequirements::imports(key, 1, 1)?)?;
        }
        for sampler in [
            LINEAR,
            SamplerDescriptor::LinearRepeat,
            SamplerDescriptor::LinearRepeatUClampV,
            SamplerDescriptor::ShadowCompare,
        ] {
            p.reserve_sampler(sampler);
        }
        for (name, size) in [
            (CONTEXT, PARAMS),
            (LEVELS, LEVEL_BYTES),
            (STAGES, STAGE_BYTES),
            (DROPS, IMPACT_BYTES),
            (QUAD, 32),
            (INDICES, 24),
        ] {
            p.reserve_buffer(BufferDesc { size }, 1)?;
            p.add_graph_requirements(GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: size as usize,
                name_bytes: 2 * name.len(),
                ..Default::default()
            })?;
        }
        let [sx, sy] = self.soil_extent;
        if sx == 0 || sy == 0 || sx > 4096 || sy > 4096 {
            return Err(GraphError::invalid_input("invalid water map extent"));
        }
        p.reserve_transient_image(SOIL, ImageDesc::rgba8(sx, sy))?;
        p.add_graph_requirements(GraphRequirements {
            passes: 1,
            accesses: 1,
            name_bytes: SOIL.len(),
            upload_bytes: (sx * sy * 4) as usize,
            ..Default::default()
        })?;
        let side = WaterSurface::RIPPLE_SIZE;
        p.reserve_raster_pass(WAVES, SampleCount::X1, |pass| {
            pass.transient_attachment(WAVES, ImageDesc::rgba16_float(side, side))?;
            pass.draws(&self.rings, 1)
        })?;
        p.reserve_raster_pass(MOTION, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.attachment()?;
            pass.draws(&self.velocity, 1)
        })?;
        p.reserve_raster_pass(HEIGHT, SampleCount::X1, |pass| {
            pass.transient_attachment(HEIGHT, ImageDesc::depth32(w, h))?;
            pass.transient_attachment(INFO, ImageDesc::rgba16_float(w, h))?;
            pass.draws(&self.surface, 1)
        })?;
        for (name, [x, y], program) in [
            (COAST, [PATCH, PATCH], &self.shore),
            (SKY, SKY_SIZE, &self.sky),
            (NARROW, [PATCH / 4; 2], &self.area),
            (BROAD, [PATCH / 16; 2], &self.area),
            (RANGE, [w.div_ceil(4), h.div_ceil(4)], &self.range),
        ] {
            p.reserve_raster_pass(name, SampleCount::X1, |pass| {
                pass.transient_attachment(name, ImageDesc::rgba16_float(x, y))?;
                pass.draws(program, 1)
            })?;
        }
        p.reserve_transient_image(GLOSS, SPECULAR)?;
        for level in 0..MIPS {
            let [x, y] = SPECULAR.mip_extent(level).unwrap();
            p.reserve_raster_pass(GLOSS, SampleCount::X1, |pass| {
                pass.transient_attachment(GLOSS, ImageDesc::rgba16_float(x, y))?;
                pass.draws(&self.filter, 1)
            })?;
            p.reserve_copy(GLOSS)?;
        }
        if quality {
            p.reserve_transient_image("water bed token", ImageDesc::rgba8(w, h))?;
            p.reserve_transient_image("water bed sun", ImageDesc::rgba16_float(w, h))?;
        }
        p.reserve_raster_pass(RESOLVE, SampleCount::X1, |pass| {
            pass.transient_attachment(DEPTH, ImageDesc::depth32(w, h))?;
            pass.transient_attachment(COLOR, ImageDesc::rgba16_float(w, h))?;
            pass.transient_attachment(REACTIVE, ImageDesc::rgba8(w, h))?;
            if quality {
                pass.attachment()?;
                pass.attachment()?;
            }
            pass.draws(&self.resolve, 1)
        })
    }
}

fn fullscreen(
    format: ShaderFormat,
    name: &str,
    bytes: &[u8],
    layout: RasterProgramDescriptor,
) -> Result<ManagedRasterProgram, ShaderImportError> {
    let fragment = crate::shader_assets::module(format, name, bytes, &[])?;
    // SAFETY: the reviewed native fragments only read declared
    // uniforms and dimension-guarded texels, and export the matching
    // colour/depth targets. Core supplies the full-screen vertex stage.
    unsafe {
        ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
            shaders: fullscreen_triangle_shaders(
                fragment,
                (name == FILTER).then_some(D3D12InlineConstantBinding {
                    register: 7,
                    space: 0,
                }),
            ),
            ..layout
        })
    }
}
#[cfg(all(
    test,
    feature = "quality-capture",
    any(feature = "vulkan", all(windows, feature = "d3d12"))
))]
pub(super) fn tank(format: ShaderFormat) -> Result<ManagedRasterProgram, ShaderImportError> {
    let name = "qa_water_tank.frag";
    let bytes = crate::quality::shader(format, name).ok_or(ShaderImportError::MissingBinaries)?;
    fullscreen(
        format,
        name,
        bytes,
        RasterProgramDescriptor {
            bindings: &[slot(0, Uniform, 64, FRAG)],
            binding_bytes: &[64],
            sampling_pairs: &[],
            color_outputs: &[HDR],
            ..SAMPLED_FULLSCREEN
        },
    )
}
