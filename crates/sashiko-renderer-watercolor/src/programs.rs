//! The only native-code import boundary. Neither the ABI nor the hash list
//! comes from the host's asset directory.
use crate::frame::{PAINT_BYTES, SHADOW_BYTES, VIEW_BYTES};
use sashiko_renderer::{
    PipelineResult,
    core::{
        ImageFormat,
        program::{
            BindingLayout, BindingType, BlendState, CompareOp, D3D12InlineConstantBinding,
            D3D12RasterShaders, DepthState, ManagedRasterProgram, RasterParameterLayout,
            RasterProgramDescriptor, RasterShaderStages, SampledImageSamplerPair, ShaderBinaries,
            ShaderFormat, ShaderStages, fullscreen_triangle_shaders,
        },
    },
    geometry::SurfaceVertex,
};
use sha2::{Digest, Sha256};
use std::path::Path;

const REVIEW: &str = include_str!("../shaders.sha256");
const BOTH: ShaderStages = ShaderStages::VERTEX.union(ShaderStages::FRAGMENT);
const PS: ShaderStages = ShaderStages::FRAGMENT;
const UNIFORM: u64 = VIEW_BYTES as u64;
const DEPTH: DepthState = DepthState::Required {
    compare: CompareOp::Less,
    write: true,
    require_load: false,
};

const fn slot(binding: u32, kind: BindingType, stages: ShaderStages) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size: if matches!(kind, BindingType::Uniform) {
            UNIFORM
        } else {
            0
        },
        stages,
    }
}
const fn pair(image_binding: u32, sampler_binding: u32) -> SampledImageSamplerPair {
    SampledImageSamplerPair {
        image_group: 0,
        image_binding,
        sampler_group: 0,
        sampler_binding,
    }
}
use BindingType::{SampledDepth, SampledImage, Sampler, Uniform};
use ImageFormat::{Rgba8Unorm, Rgba16Float};
const POST: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    entry: "main",
    vertex_stride: 0,
    secondary_vertex_stride: 0,
    vertex_attributes: &[],
    parameters: RasterParameterLayout {
        size: 0,
        stages: ShaderStages::EMPTY,
    },
    color_outputs: &[Rgba16Float, Rgba16Float],
    bindings: &[
        slot(0, Uniform, PS),
        slot(1, SampledImage, PS),
        slot(2, SampledImage, PS),
        slot(3, SampledDepth, PS),
        slot(4, Sampler, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0],
    sampling_pairs: &[pair(1, 4), pair(2, 4), pair(3, 4)],
    blend: BlendState::Replace,
    depth: DepthState::Disabled,
    shaders: ShaderBinaries::metadata_only(),
};

const COMPOSITE: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    color_outputs: &[Rgba16Float],
    bindings: &[
        slot(0, Uniform, PS),
        slot(1, SampledImage, PS),
        slot(2, SampledImage, PS),
        slot(3, SampledDepth, PS),
        slot(4, SampledImage, PS),
        slot(5, SampledImage, PS),
        slot(6, Sampler, PS),
        slot(7, Sampler, PS),
        slot(8, SampledImage, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0, 0, 0, 0, 0],
    sampling_pairs: &[
        pair(1, 6),
        pair(2, 7),
        pair(3, 7),
        pair(4, 6),
        pair(4, 7),
        pair(5, 7),
        pair(8, 7),
    ],
    ..POST
};
const SHADOW: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    vertex_stride: SurfaceVertex::STRIDE,
    vertex_attributes: &[SurfaceVertex::ATTRIBUTES[0]],
    parameters: RasterParameterLayout {
        size: SHADOW_BYTES,
        stages: ShaderStages::VERTEX,
    },
    color_outputs: &[],
    bindings: &[],
    binding_bytes: &[],
    sampling_pairs: &[],
    depth: DEPTH,
    ..POST
};
const WASH: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    vertex_stride: SurfaceVertex::STRIDE,
    vertex_attributes: SurfaceVertex::ATTRIBUTES,
    parameters: RasterParameterLayout {
        size: PAINT_BYTES,
        stages: BOTH,
    },
    color_outputs: &[Rgba16Float, Rgba8Unorm],
    bindings: &[
        slot(0, Uniform, BOTH),
        slot(1, SampledImage, BOTH),
        slot(2, Sampler, BOTH),
        slot(3, SampledDepth, PS),
        slot(4, Sampler, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0],
    sampling_pairs: &[pair(1, 2), pair(3, 4)],
    depth: DEPTH,
    ..POST
};

/// Immutable native programs. Loading and digest checking happen only during setup.
#[derive(Clone)]
pub struct WatercolorPrograms {
    pub(crate) shadow: ManagedRasterProgram,
    pub(crate) wash: ManagedRasterProgram,
    pub(crate) reduce: ManagedRasterProgram,
    pub(crate) horizontal: ManagedRasterProgram,
    pub(crate) vertical: ManagedRasterProgram,
    pub(crate) paper: ManagedRasterProgram,
}

impl WatercolorPrograms {
    /// `root` contains `vulkan/` or `d3d12/` as emitted by `cargo xtask shaders watercolor`.
    pub fn load(format: ShaderFormat, root: &Path) -> PipelineResult<Self> {
        Self::import(format, |name| {
            Ok(std::fs::read(
                root.join(format.asset_directory()).join(name),
            )?)
        })
    }

    /// Read stages from a host asset store. Each name includes its file extension.
    pub fn import(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
    ) -> PipelineResult<Self> {
        if !matches!(format, ShaderFormat::SpirV | ShaderFormat::Dxil) {
            return Err("watercolor requires a native shader format".into());
        }
        let mut checked = |stage: &str| -> PipelineResult<Vec<u8>> {
            let name = format!("{stage}.{}", format.extension());
            let bytes = read(&name)?;
            let actual = format!("{:x}", Sha256::digest(&bytes));
            if !REVIEW
                .lines()
                .any(|row| row.split_once("  ") == Some((actual.as_str(), name.as_str())))
            {
                return Err(format!("unreviewed watercolor stage: {name}").into());
            }
            Ok(bytes)
        };
        let mut build = |layout: RasterProgramDescriptor<'static>,
                         vs: Option<&str>,
                         ps: Option<&str>|
         -> PipelineResult<ManagedRasterProgram> {
            let vertex = vs.map(&mut checked).transpose()?;
            let fragment = ps.map(&mut checked).transpose()?;
            let shaders = if let Some(vertex) = vertex.as_deref() {
                let stages = RasterShaderStages {
                    vertex,
                    fragment: fragment.as_deref(),
                };
                match format {
                    ShaderFormat::SpirV => ShaderBinaries::vulkan(stages),
                    ShaderFormat::Dxil => ShaderBinaries::d3d12(D3D12RasterShaders {
                        stages,
                        inline_constants: Some(D3D12InlineConstantBinding {
                            register: 7,
                            space: 0,
                        }),
                    }),
                    _ => unreachable!(),
                }
            } else {
                let bytes = fragment.as_deref().expect("fullscreen fragment");
                let fragments = match format {
                    ShaderFormat::SpirV => ShaderBinaries::vulkan(bytes),
                    ShaderFormat::Dxil => ShaderBinaries::d3d12(bytes),
                    _ => unreachable!(),
                };
                fullscreen_triangle_shaders(fragments, None)
            };
            // SAFETY: Only the six fixed pairings below can reach here. Both
            // formats are pinned by stage, reviewed against these layouts and
            // the core fullscreen or SurfaceVertex inputs. Fixed float4 fields
            // only (no dynamic CB indexing), no storage or side effects. All
            // image reads use the listed samplers at explicit level zero,
            // including depth and edge taps. See shaders/ and the cook ABI check.
            Ok(unsafe {
                ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                    shaders,
                    ..layout
                })?
            })
        };
        Ok(Self {
            shadow: build(SHADOW, Some("shadow.vert"), None)?,
            wash: build(WASH, Some("wash.vert"), Some("wash.frag"))?,
            reduce: build(POST, None, Some("reduce.frag"))?,
            horizontal: build(POST, None, Some("horizontal.frag"))?,
            vertical: build(POST, None, Some("vertical.frag"))?,
            paper: build(COMPOSITE, None, Some("paper.frag"))?,
        })
    }
}
